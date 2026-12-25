use super::{finding, finding_sites, run};

#[test]
fn native_targets_report_each_unlinked_gap_at_its_authored_span() {
    let source = r#"component App:
  state n = 0
  view:
    column gap=(n == 0 ? "24px" : `calc(10vw + ${n}px)`):
      row row-gap=`calc(10vw + ${n}px)`
"#;
    let repaired = source.replace("`calc(10vw + ${n}px)`", "`${n}px`");
    for command in [
        "exact check ios",
        "exact check android",
        "exact check macos",
        "exact build ios --release --plan",
        "exact build android --release --plan",
    ] {
        let errors = run(command, &[("app.contract", source.as_bytes())])
            .0
            .findings;
        assert_eq!(errors.len(), 2, "{command}: {errors:?}");
        for (error, name) in errors.iter().zip(["gap", "row-gap"]) {
            assert!(error.message.contains(" for column-gap, row-gap.") || name == "row-gap");
            let range = error.range.as_ref().unwrap();
            assert_eq!(&source[range.start..range.end], name);
            assert_eq!(error.actual.as_deref(), Some("style-binding.computed"));
            assert!(error.expected.as_ref().unwrap().contains("pixel"));
        }
        if command.starts_with("exact check") {
            let (outcome, ..) = run(command, &[("app.contract", repaired.as_bytes())]);
            assert_eq!(outcome.exit_code, 0, "{command}");
        }
    }
}

#[test]
fn native_targets_shrink_one_line_of_plain_text() {
    let source = |view: &str| format!("component App:\n  view:\n    {view}\n");
    let line = source(r#"text "A" white-space="nowrap" text-fit="shrink 90%""#);
    let title = source(r#"button "A" white-space="nowrap" text-fit="shrink 90%""#);
    for host in ["ios", "android", "macos"] {
        let check = |source: &str| {
            run(
                &format!("exact check {host}"),
                &[("app.contract", source.as_bytes())],
            )
            .0
        };
        let out = check(&line);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        let out = check(&title);
        let error = finding(&out, "value.style.fit").unwrap();
        let range = error.range.as_ref().unwrap();
        assert_eq!(&title[range.start..range.end], "text-fit", "{host}");
        let repair = error.expected.as_deref().unwrap();
        assert!(repair.contains("title of a `button`"), "{host}: {repair}");
    }
}

#[test]
fn two_finger_world_refusal_points_to_the_undeclared_entry() {
    let manifest = br#"{
      "app": {"id":"org.exact.game","name":"Game"},
      "worlds": {"garden":"exact-game-plant-life"},
      "apple": {"twoFingerWorlds":["garden","w\u006frld"]}
    }"#;
    let files: super::Files = &[
        ("app.json", manifest),
        (
            "app.contract",
            b"component App:\n  view:\n    text \"Ready\"\n",
        ),
    ];
    for cmd in [
        "exact check ios --strict",
        "exact build ios --plan",
        "exact build ios --release --plan",
    ] {
        let (out, _) = run(cmd, files);
        assert_eq!(out.exit_code, 1, "{cmd}: {:?}", out.findings);
        let error = finding(&out, "apple.twoFingerWorlds").unwrap();
        assert_eq!(error.id, "check.finding");
        let range = error.range.as_ref().unwrap();
        assert_eq!(range.file, "app.json");
        assert_eq!(&manifest[range.start..range.end], br#""w\u006frld""#);
    }
}

#[test]
fn ios_accepts_intersection_list_edges_and_offsets() {
    let source = r#"component App:
  state count = 10
  action loadMore:
    count = min(count + 10, 50)
  view:
    list virtualized=true height=200 estimated-item-height=44:
      for i in range(min(count, 50)) key=i:
        text `Row ${i}` height=44 intersect=loadMore
"#;
    let (web, _) = run(
        "exact check web",
        &[
            (
                "app.json",
                br#"{"app":{"id":"com.example.feed","name":"Feed"}}"#,
            ),
            ("app.contract", source.as_bytes()),
        ],
    );
    assert_eq!(web.exit_code, 0, "{:?}", web.findings);
    let (ios, _) = run("exact check ios", &[("app.contract", source.as_bytes())]);
    assert_eq!(ios.exit_code, 0, "{:?}", ios.findings);
    let fixed = source
        .replace(" intersect=loadMore", "")
        .replace("list virtualized", "list reachend=loadMore virtualized");
    let offsets = r#"component App:
  state top = 0
  action moved(x: number, y: number):
    top = y
  view:
    scroll height=200 scroll=moved:
      text `Offset ${top}` height=600
"#;
    for repair in [fixed.as_str(), offsets] {
        let (ios, _) = run("exact check ios", &[("app.contract", repair.as_bytes())]);
        assert_eq!(ios.exit_code, 0, "{:?}", ios.findings);
    }
}

#[test]
fn module_refusal_names_only_unlinked_calls_and_explains_the_repair() {
    let entry = br#"use PhotoAsset, pickMedia as attach from "@exact/photos"
use scheduleLocal from "@exact/notifications"
use writeText from "@exact/clipboard"
component Recorder:
  mutation saved as shape PhotoAsset[]
  action record:
    writeText(text="Recording")
    send saved = attach()
    scheduleLocal(id="meal", title="Log a meal")
  view:
    button "Record" press=record
"#;
    let manifest = br#"{
      "app": {"id": "com.example.sample", "name": "Sample"},
      "host": {"ios": {}},
      "packages": ["@exact/photos", "@exact/notifications", "@exact/clipboard"],
      "grants": ["notifications.deliver", "clipboard.write"]
    }"#;
    let (out, _) = run(
        "exact check ios",
        &[("app.json", manifest), ("app.contract", entry)],
    );
    assert_eq!(out.exit_code, 1);
    assert_eq!(finding_sites(&out, "modules.send"), [("app.contract", 8)]);
    let d = finding(&out, "modules.send").unwrap();
    assert_eq!(out.result["errors"], 1);
    let consequences: Vec<_> = d
        .consequences
        .iter()
        .map(|c| c.actual.as_deref().unwrap())
        .collect();
    assert_eq!(consequences, ["completion.modules", "send.modules"]);
    for detail in ["no linked provider", "`pickMedia` from `@exact/photos`"] {
        assert!(d.message.contains(detail), "{d:?}");
    }
    assert!(!d.message.contains("clipboard") && !d.message.contains("scheduleLocal"));
    let repair = d.expected.as_deref().unwrap();
    assert!(repair.contains("exact module new") && repair.contains("modules/<slug>/ios/"));
    let exact_diag::Action::Command { argv } = &d.fixes[0].action else {
        panic!("expected module help in {d:?}");
    };
    assert_eq!(argv, &["exact", "help", "module"]);
}

#[test]
fn names_the_refused_touch_action_and_admits_each_literal_repair() {
    let source = r#"component App:
  view:
    row touch-action="pan-left pan-y":
      text "Entry"
"#;
    let files = [("app.contract", source.as_bytes())];
    let (out, _) = run("exact check ios", &files);
    assert_eq!(out.exit_code, 1);
    let [error] = out.findings.as_slice() else {
        panic!("{:?}", out.findings)
    };
    let range = error.range.as_ref().unwrap();
    assert_eq!(
        (range.file.as_str(), range.line, range.column),
        ("app.contract", 3, 9)
    );
    assert_eq!(&source[range.start..range.end], "touch-action");
    assert_eq!(
        error.actual.as_deref(),
        Some("host.ios.node.0.style.touch_action")
    );
    assert!(
        error.message.contains(r#"touch-action="pan-left pan-y""#),
        "{error:?}"
    );
    let repair = error.expected.as_deref().unwrap();
    for value in ["auto", "none", "pan-x", "pan-y"] {
        assert!(repair.contains(value), "{repair}");
        let fixed = source.replace("pan-left pan-y", value);
        let (out, _) = run("exact check ios", &[("app.contract", fixed.as_bytes())]);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    }
    let (plan, _) = run("exact build ios --plan", &files);
    let reasons = plan.result["native_reasons"].as_array().unwrap();
    let reason = reasons
        .iter()
        .find(|r| r["kind"] == "uikit_style_unsupported")
        .unwrap();
    let detail = reason["detail"].as_str().unwrap();
    assert!(detail.contains("app.contract:3:9"), "{detail}");
    assert!(
        detail.contains(&error.message) && detail.contains(repair),
        "{detail}"
    );
}

#[test]
fn refused_touch_action_keeps_the_controls_own_error() {
    let app = br#"component App:
  view:
    input type="time" step="30" touch-action="pan-left pan-y" aria-label="Time"
"#;
    let (out, _) = run("exact check ios", &[("app.contract", app)]);
    assert!(finding(&out, "host.ios.node.0.style.touch_action").is_some());
    assert!(finding(&out, "host.ios.time-precision").is_some());
}

#[test]
fn percentage_choices_name_only_inexact_literals_and_offer_admitted_values() {
    let source = r#"component App:
  state wide = false
  view:
    row(width=300):
      column(width=wide ? "50%" : "33.333%", height=8)
"#;
    let check = |text: &str| run("exact check ios", &[("app.contract", text.as_bytes())]).0;
    let out = check(source);
    assert_eq!(out.exit_code, 1);
    let key = "style-binding.computed";
    let error = finding(&out, key).unwrap();
    let range = error.range.as_ref().unwrap();
    assert_eq!(&source[range.start..range.end], "width");
    assert_eq!(range.line, 5);
    assert!(error.message.contains("33.333%"), "{error:?}");
    assert!(!error.message.contains("50%"));
    let hint = error.expected.as_deref().unwrap();
    assert!(
        hint.contains("hundredths of a percent") && hint.contains("33.33%"),
        "{hint}"
    );
    let (plan, _) = run(
        "exact build ios --plan",
        &[("app.contract", source.as_bytes())],
    );
    let reason = &plan.result["native_reasons"][0];
    assert_eq!(reason["kind"], "core_engine_unsupported");
    assert!(
        reason["detail"].as_str().unwrap().contains(hint),
        "{reason}"
    );
    for value in ["33.33%", "33.330%", "3333e-2%"] {
        let fixed = check(&source.replace("33.333%", value));
        assert_eq!(fixed.exit_code, 0, "{value}: {:?}", fixed.findings);
    }

    let mixed = source.replace("50%", "66.667%")
        + "      column(overflow-x=wide ? \"hidden\" : \"scroll\")\n";
    let out = check(&mixed);
    let [width, overflow] = out.findings.as_slice() else {
        panic!("{:?}", out.findings);
    };
    assert_eq!(width.range.as_ref().unwrap().line, 5);
    assert!(width.related.is_empty());
    for value in ["33.333%", "66.667%", "66.67%"] {
        assert!(width.message.contains(value), "{width:?}");
    }
    assert_eq!(overflow.range.as_ref().unwrap().line, 6);
    assert_eq!(overflow.actual.as_deref(), Some(key));
    assert!(!overflow.message.contains("percent"));
    assert!(overflow.expected.is_none());
}

#[test]
fn percentage_advice_keeps_the_other_refused_choice() {
    let source = r#"component App:
  state wide = false
  view:
    column(width=wide ? "21474836.48%" : "33.333%")
"#;
    let check = |text: &str| run("exact check ios", &[("app.contract", text.as_bytes())]).0;
    let out = check(source);
    let [precision, range] = out.findings.as_slice() else {
        panic!("{:?}", out.findings);
    };
    assert_eq!(precision.actual.as_deref(), Some("style-binding.computed"));
    assert!(precision.message.contains("33.33%"));
    assert!(!precision.message.contains("21474836.48%"));
    assert_eq!(range.range, precision.range);
    let rounded = check(&source.replace("33.333%", "33.33%"));
    assert_eq!(rounded.findings.as_slice(), std::slice::from_ref(range));
}

#[test]
fn percentage_advice_names_the_authored_shorthand_once() {
    let source = r#"component App:
  state wide = false
  view:
    column(padding=wide ? "50%" : "33.333%")
"#;
    let literal = source.replace(r#"wide ? "50%" : "#, "");
    for text in [source, &literal] {
        let files = &[("app.contract", text.as_bytes())];
        let (check, _) = run("exact check ios", files);
        let [error] = check.findings.as_slice() else {
            panic!("{:?}", check.findings);
        };
        assert!(error.message.contains("1 occurrence"), "{error:?}");
        assert!(error.related.is_empty());
        if text == literal {
            let keys: Vec<_> = std::iter::once(error)
                .chain(&error.consequences)
                .map(|d| d.actual.as_deref().unwrap())
                .collect();
            assert_eq!(
                keys,
                [
                    "value.style.padding_bottom",
                    "value.style.padding_left",
                    "value.style.padding_right",
                    "value.style.padding_top"
                ]
            );
        }
        let (plan, _) = run("exact build ios --plan", files);
        let detail = plan.result["native_reasons"][0]["detail"].as_str().unwrap();
        let rendered = exact_cli::render::envelope(&check);
        for message in [rendered.as_str(), detail] {
            assert!(message.contains("`padding`"), "{message}");
            assert_eq!(message.matches("33.333%").count(), 1, "{message}");
            assert_eq!(message.matches("33.33%").count(), 1, "{message}");
        }
    }
}

#[test]
fn percentage_plan_locates_the_imported_property_in_json_and_text() {
    let files: super::Files = &[
        (
            "app.contract",
            b"use Panel from \"./Panel.contract\"\ncomponent App:\n  view:\n    Panel()\n",
        ),
        (
            "Panel.contract",
            b"component Panel:\n  view:\n    column(width=\"33.333%\")\n",
        ),
    ];
    let (plan, _) = run("exact build ios --plan --json", files);
    let reason = &plan.result["native_reasons"][0];
    assert_eq!(reason["path"], "Panel.contract", "{reason}");
    let text = exact_cli::render::envelope(&plan);
    for message in [reason["detail"].as_str().unwrap(), &text] {
        for term in ["Panel.contract:3:12", "33.333%", "33.33%"] {
            assert_eq!(message.matches(term).count(), 1, "{message}");
        }
    }
}

#[test]
fn percentage_precision_advice_excludes_out_of_range_literals() {
    let source = r#"component App:
  view:
    column:
      row max-width="1.2347e1%"
      row max-width="21474836.48%"
"#;
    let (out, _) = run("exact check ios", &[("app.contract", source.as_bytes())]);
    let [precision, range] = out.findings.as_slice() else {
        panic!("{:?}", out.findings);
    };
    assert_eq!(precision.actual.as_deref(), Some("value.style.max_width"));
    assert_eq!(precision.range.as_ref().unwrap().line, 4);
    for term in ["max-width", "1.2347e1%", "12.35%"] {
        assert!(precision.message.contains(term), "{precision:?}");
    }
    assert!(precision.related.is_empty());
    assert_eq!(range.range.as_ref().unwrap().line, 5);
    assert_eq!(range.actual, precision.actual);
    assert!(range.expected.is_none());
}

#[test]
fn distinguishes_computed_touch_action_from_other_computed_styles() {
    let source = r#"component App:
  state active = false
  state custom = "visible"
  view:
    column:
      row touch-action=(active ? "auto" : "pan-left pan-y")
      row touch-action="pan-y"
"#;
    let overflow = r#"      row overflow-x=(active ? "hidden" : custom)"#;
    let mixed = format!("{source}{overflow}\n");
    let (out, _) = run("exact check ios", &[("app.contract", mixed.as_bytes())]);
    let key = "host.ios.node.1.style.touch_action";
    let refusal = finding(&out, key).unwrap();
    for choice in ["auto", "pan-left pan-y"] {
        assert!(refusal.message.contains(choice), "{refusal:?}");
    }
    assert!(refusal.expected.as_deref().unwrap().contains("literal"));
    assert_eq!(finding_sites(&out, key), [("app.contract", 6)]);
    assert_eq!(
        finding_sites(&out, "style-binding.computed"),
        [("app.contract", 8)]
    );
    assert_eq!(out.result["errors"], 2);
    let (single, _) = run("exact check ios", &[("app.contract", source.as_bytes())]);
    assert_eq!(single.result["errors"], 1);
    assert!(finding(&single, key).is_some());
}

#[test]
fn ios_warns_only_for_purposes_missing_from_the_selected_providers() {
    let source = br#"use allowed from "local/where"
use scan from "local/camera"
component App:
  mutation answer as shape bool
  action locate:
    send answer = allowed()
  action capture:
    send answer = scan()
  view:
    column:
      button "Locate" press=locate
      button "Scan" press=capture
"#;
    let manifest = br#"{
      "app": {"id": "com.example.map", "name": "Map"},
      "packages": ["local/where", "local/camera"],
      "grants": ["geolocation", "media.camera"],
      "apple": {"permissions": {
        "NSCameraUsageDescription": "Scan an item.",
        "NSMicrophoneUsageDescription": "Record a note.",
        "NSLocationWhenInUseUsageDescription": "Show nearby items."
      }}
    }"#;
    let files: super::Files = &[
        ("app.contract", source),
        ("app.json", manifest),
        (
            "modules/where/module.contract",
            b"module:\n  requires geolocation\n  async allowed() -> bool\n",
        ),
        ("modules/where/ios/Where.swift", b""),
        (
            "modules/camera/module.contract",
            b"module:\n  requires media.camera\n  present scan() -> bool\n",
        ),
        ("modules/camera/ios/Camera.swift", b""),
    ];
    let microphone = "apple.permissions.NSMicrophoneUsageDescription";
    for cmd in ["exact check ios", "exact build ios --release --plan"] {
        let (out, _) = run(cmd, files);
        assert_eq!(out.exit_code, 0, "{cmd}: {:?}", out.findings);
        let [warning] = out.findings.as_slice() else {
            panic!("{cmd} expected one omitted purpose, got {:?}", out.findings);
        };
        assert_eq!(warning.id, "check.warning");
        assert_eq!(warning.actual.as_deref(), Some(microphone));
        assert!(warning.message.contains(microphone));
        assert!(warning.message.contains("Info.plist"));
    }
    assert_eq!(run("exact check ios --strict", files).0.exit_code, 1);
    assert!(run("exact check", files).0.findings.is_empty());

    let mut unused = files.to_vec();
    unused[0].1 = b"component App:\n  view:\n    text \"Items\"\n";
    let (out, _) = run("exact check ios", &unused);
    assert_eq!(out.findings.len(), 3, "{:?}", out.findings);
    assert!(finding(&out, "apple.permissions.NSCameraUsageDescription").is_some());
    let location = "apple.permissions.NSLocationWhenInUseUsageDescription";
    assert!(finding(&out, location).is_some());
    assert!(finding(&out, microphone).is_some());
}

#[test]
fn stateless_fetch_grant_is_one_warning_for_checks_and_mobile_builds() {
    let contract = b"component App:\n  resource answer = probe() as shape string else empty()\n  view:\n    text answer\n";
    let entry = br#"export function probe() { return typeof fetch; }
export const grants = "net.fetch https://api.example.test";"#;
    let files: super::Files = &[("app.contract", contract), ("app.ts", entry)];
    for cmd in [
        "exact check",
        "exact check ios",
        "exact check android",
        "exact build ios --plan",
        "exact build android --plan",
    ] {
        let (out, _) = run(cmd, files);
        assert_eq!(out.exit_code, 0, "{cmd}: {:?}", out.findings);
        let skipped = cmd == "exact check ios" && exact_js_ts_build::Tools::resolve().is_err();
        assert_eq!(
            finding(&out, "contract-ts-tools-missing").is_some(),
            skipped
        );
        assert_eq!(
            out.findings.len(),
            1 + usize::from(skipped),
            "{cmd}: {:?}",
            out.findings
        );
        assert!(out.findings.iter().all(|d| d.id == "check.warning"));
        assert_eq!(
            finding_sites(&out, "[grant-stateless-fetch]"),
            [("app.ts", 2)]
        );
    }
    let (strict, _) = run("exact build ios --plan --strict", files);
    assert_eq!(strict.exit_code, 1);
    assert_eq!(strict.findings[0].id, "check.warning");
    let plain = b"component App:\n  view:\n    text \"Ready\"\n";
    let (out, _) = run("exact check ios", &[("app.contract", plain), files[1]]);
    assert!(out.findings.is_empty(), "{:?}", out.findings);
}

#[test]
fn notifications_are_linked_on_standalone_apple_hosts_and_web() {
    let entry = br#"use scheduleLocal from "@exact/notifications"
component App:
  action remind:
    scheduleLocal(id="review", title="Read", body="Chapter 3", requestPermission=true)
  view:
    button "Notify" press=remind
"#;
    let manifest = br#"{
      "app": {"id": "dev.exact.sample", "name": "Sample"},
      "packages": ["@exact/notifications"],
      "grants": ["notifications.deliver"]
    }"#;
    for op in ["exact check ios", "exact check macos", "exact check web"] {
        let (out, _) = run(op, &[("app.json", manifest), ("app.contract", entry)]);
        assert_eq!(out.exit_code, 0, "{op}: {:?}", out.findings);
    }
}

#[test]
fn notification_permission_is_scoped_to_the_authored_case() {
    let manifest = br#"{"app":{"id":"dev.exact.read","name":"Read"},"packages":["@exact/notifications"],"grants":["notifications.deliver"]}"#;
    let entry = br#"use scheduleLocal from "@exact/notifications"
component App:
  action remind:
    scheduleLocal(id="review", title="Read", body="Chapter 3", requestPermission=true)
  view:
    button "Notify" press=remind testId="notify"
"#;
    let tests = br#"test "approved":
  prefer permission.notifications granted
  tap "notify"
  expect no failures
test "blocked":
  prefer permission.notifications denied
  tap "notify"
  expect no failures
test "absent":
  tap "notify"
  expect no failures
"#;
    let (out, _) = run(
        "exact test",
        &[
            ("app.json", manifest),
            ("app.contract", entry),
            ("app.test.contract", tests),
        ],
    );
    let rows = out.result["tests"].as_array().unwrap();
    assert_eq!(rows.len(), 3, "{:?}", out.findings);
    assert_eq!(rows[0]["failures"], serde_json::json!([]), "{rows:?}");
    assert!(
        rows[1]["failures"].to_string().contains("PermissionDenied"),
        "{rows:?}"
    );
    assert!(
        !rows[2]["failures"].as_array().unwrap().is_empty(),
        "{rows:?}"
    );
}

#[test]
fn scroll_behavior_refusals_name_the_declaration_and_repair() {
    let source = r#"component App:
  view:
    scroll height=100 scroll-behavior="smooth":
      text "Today"
"#;
    for host in ["macos", "android"] {
        let (report, _) = run(
            &format!("exact check {host}"),
            &[("app.contract", source.as_bytes())],
        );
        let error = finding(&report, "style.scroll_behavior").unwrap();
        let range = error.range.as_ref().unwrap();
        assert_eq!(&source[range.start..range.end], "scroll-behavior");
        assert!(error
            .expected
            .as_deref()
            .unwrap()
            .contains("Omit `scroll-behavior`"));
    }
}

#[test]
fn source_link_returns_a_browser_result_on_supported_hosts() {
    let entry =
        include_bytes!("../../../modules/packages/in-app-browser/tests/reader/app.contract");
    let manifest = include_bytes!("../../../modules/packages/in-app-browser/tests/reader/app.json");
    let files = [("app.json", &manifest[..]), ("app.contract", &entry[..])];
    for op in [
        "exact check ios",
        "exact check android",
        "exact check macos",
        "exact check web",
    ] {
        let (out, _) = run(op, &files);
        assert_eq!(out.exit_code, 0, "{op}: {:?}", out.findings);
    }
    let tests =
        include_bytes!("../../../modules/packages/in-app-browser/tests/reader/app.test.contract");
    let (out, _) = run(
        "exact test",
        &[files[0], files[1], ("app.test.contract", tests)],
    );
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let (out, _) = run("exact check linux", &files);
    assert!(
        finding(&out, "[contract-module-target-unsupported]").is_some(),
        "{:?}",
        out.findings
    );
    let collection = String::from_utf8_lossy(entry).replace(
        "component App:",
        "type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (title desc)
component App:",
    ) + "      list virtualized=true height=384 estimated-item-height=48:
        for n in notes:
          text n.title
";
    let mut world: serde_json::Value = serde_json::from_slice(manifest).unwrap();
    world["worlds"] = serde_json::json!({"world":"exact-game-plant-life"});
    let world = world.to_string();
    let canvas = format!(
        "{}      canvas surface=world() width=40 height=32\n",
        String::from_utf8_lossy(entry)
    );
    fn refuse(command: &str, inputs: super::Files<'_>, reason: &str) {
        let (out, _) = run(command, inputs);
        let mut errors = out
            .findings
            .iter()
            .filter(|d| d.message.contains("openBrowser"));
        let error = errors
            .next()
            .unwrap_or_else(|| panic!("{command}: {:?}", out.findings));
        assert!(
            error.message.contains(reason) && errors.next().is_none(),
            "{command}: {:?}",
            out.findings
        );
        assert_ne!(out.exit_code, 0);
    }
    for host in ["android", "ios", "macos"] {
        for command in [
            format!("exact check {host}"),
            format!("exact build {host} --plan"),
        ] {
            refuse(
                &command,
                &[files[0], ("app.contract", collection.as_bytes())],
                "collections",
            );
            if host == "android" {
                refuse(&format!("{command} --host-pack stage"), &files, "host pack");
            } else {
                refuse(
                    &command,
                    &[
                        ("app.json", world.as_bytes()),
                        ("app.contract", canvas.as_bytes()),
                    ],
                    "worlds",
                );
            }
        }
    }
    let bare = String::from_utf8_lossy(entry).replace("send reader = ", "");
    let invalid = [files[0], ("app.contract", bare.as_bytes())];
    for command in [
        "exact build macos --dmg",
        "exact build android --host-pack stage --sdk simulator",
        "exact build android --host-pack stage --release --plan",
        "exact build ios --profile play",
        "exact build ios --store-input bad",
    ] {
        let (out, _) = run(command, &invalid);
        assert_eq!(out.exit_code, 2, "{command}: {:?}", out.findings);
    }
    let (out, _) = run("exact check web", &invalid);
    assert!(finding(&out, "[contract-module-kind]")
        .unwrap()
        .message
        .contains("send"));

    for text in ["missingName", "\"Ready\""] {
        let source = format!("component App:\n  view:\n    text {text}\n");
        let unused = [files[0], ("app.contract", source.as_bytes())];
        let (out, _) = run("exact build ios --sdk device", &unused);
        assert_eq!(out.findings[0].id, "build.signing-unavailable");
        if !cfg!(windows) {
            let (out, _) = run("exact build android --host-pack stage", &unused);
            assert_eq!(out.exit_code, 2, "{:?}", out.findings);
            assert!(out.findings[0].message.contains("Windows"));
        }
    }
}

#[test]
fn location_answers_on_supported_hosts() {
    let entry = include_bytes!("../../../modules/packages/location/tests/nearby/app.contract");
    let manifest = include_bytes!("../../../modules/packages/location/tests/nearby/app.json");
    let tests = include_bytes!("../../../modules/packages/location/tests/nearby/app.test.contract");
    let files = [
        ("app.json", &manifest[..]),
        ("app.contract", &entry[..]),
        ("app.test.contract", &tests[..]),
    ];
    for op in [
        "exact check ios",
        "exact check android",
        "exact check web",
        "exact test",
    ] {
        let (out, _) = run(op, &files);
        assert_eq!(out.exit_code, 0, "{op}: {:?}", out.findings);
    }
    for host in ["macos", "linux"] {
        let (out, _) = run(&format!("exact check {host}"), &files);
        let refusal = finding(&out, "[contract-module-target-unsupported]");
        assert!(refusal.is_some(), "{host}: {:?}", out.findings);
    }
    let silent = String::from_utf8_lossy(manifest).replace(
        "NSLocationWhenInUseUsageDescription",
        "NSCameraUsageDescription",
    );
    let (out, _) = run(
        "exact check ios",
        &[("app.json", silent.as_bytes()), files[1]],
    );
    assert!(
        finding(&out, "[manifest-usage-description-missing]").is_some(),
        "{:?}",
        out.findings
    );
}

#[test]
fn compositionend_requires_an_editor_with_a_commit_signal() {
    let app = include_bytes!("../../../apple/tool/tests/fields/composition.contract");
    for host in ["ios", "macos", "android", "linux", "web"] {
        let (report, _) = run(
            &format!("exact check {host}"),
            &[
                ("app.contract", app),
                ("app.json", include_bytes!("../../../apps/hello/app.json")),
            ],
        );
        let admitted = matches!(host, "ios" | "macos" | "web" | "android");
        assert_eq!(report.exit_code, i32::from(!admitted), "{host} {report:?}");
        if !admitted {
            assert!(
                report
                    .findings
                    .iter()
                    .any(|d| d.message.contains("compositionend") && d.message.contains("submit")),
                "{host} {report:?}"
            );
        }
    }
}

#[test]
fn markdown_block_moves_need_a_web_or_apple_entry() {
    let source = br#"component App:
  state body = "top\n\nbottom"
  action up:
    format("draft", "moveBlockUp")
  action down:
    format("draft", "moveBlockDown")
  view:
    column:
      textarea id="draft" aria-label="Draft" markup="markdown" bind=body
      button "Up" press=up
      button "Down" press=down
"#;
    let files = [("app.contract", &source[..])];
    for host in ["ios", "macos", "android", "linux"] {
        let (out, _) = run(&format!("exact check {host}"), &files);
        let key = "command.format";
        if matches!(host, "ios" | "macos") {
            assert!(out.findings.is_empty(), "{host} {:?}", out.findings);
            continue;
        }
        assert_eq!(out.findings.len(), 1, "{host} {:?}", out.findings);
        assert_eq!(
            finding_sites(&out, key),
            [("app.contract", 4), ("app.contract", 6)],
            "{host} {:?}",
            out.findings
        );
        let hint = finding(&out, key).unwrap().expected.as_deref().unwrap();
        assert!(hint.contains("web, iOS or macOS") && hint.contains("Remove"));
    }
}

#[test]
fn block_handles_need_a_host_that_offers_the_moves() {
    let source = br#"component App:
  state body = "top"
  view:
    textarea aria-label="Draft" markup="markdown" bind=body -exact-block-handles=true
"#;
    for host in ["ios", "macos", "android", "linux"] {
        let (out, _) = run(
            &format!("exact check {host}"),
            &[("app.contract", &source[..])],
        );
        let refused = (out.findings.iter()).any(|f| f.message.contains("-exact-block-handles"));
        assert_eq!(refused, !matches!(host, "ios" | "macos"), "{host}");
        assert_eq!(
            refused,
            !out.findings.is_empty(),
            "{host} {:?}",
            out.findings
        );
    }
}

#[test]
fn markdown_format_keeps_other_linux_refusals() {
    let source = r#"component App:
  action apply:
    format("draft", "bold")
  view:
    column wakelock="screen":
      textarea id="draft" aria-label="Draft" markup="markdown"
      button "Bold" press=apply
"#;
    let manifest = br#"{"app":{"id":"dev.exact.editor","name":"Editor"}}"#;
    let check = |app: &str| {
        let files = [
            ("app.contract", app.as_bytes()),
            ("app.json", &manifest[..]),
        ];
        run("exact check linux", &files).0
    };
    let out = check(source);
    let key = "command.format";
    assert_eq!(finding_sites(&out, key), [("app.contract", 3)]);
    let hint = finding(&out, key).unwrap().expected.as_deref().unwrap();
    assert!(
        hint.contains("web") && !hint.contains("moveBlock"),
        "{hint}"
    );
    assert_eq!(finding_sites(&out, "prop.wakelock"), [("app.contract", 5)]);

    let origin = include_str!("../../../contract/corpus/origin-collection.contract")
        .replace("    draft = v", r#"    format("draft", "moveBlockUp")"#);
    let out = check(&origin);
    let range = finding(&out, key).unwrap().range.as_ref().unwrap();
    assert_eq!(&origin[range.start..range.end], "format");
    assert_eq!(out.findings.len(), 1);
}
