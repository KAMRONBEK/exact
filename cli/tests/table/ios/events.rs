//! Events, moves and pans that only some hosts deliver.

use super::*;

#[test]
fn compositionend_requires_an_editor_with_a_commit_signal() {
    let app = include_bytes!("../../../../apple/tool/tests/fields/composition.contract");
    for host in ["ios", "macos", "android", "linux", "web"] {
        let (report, _) = run(
            &format!("exact check {host}"),
            &[
                ("app.contract", app),
                (
                    "app.json",
                    include_bytes!("../../../../apps/hello/app.json"),
                ),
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
fn linux_refuses_compositionstart() {
    let app = include_str!("../../../../apple/tool/tests/fields/composition.contract")
        .replace("compositionend=", "compositionstart=");
    for host in ["web", "android", "ios", "macos", "linux", "windows"] {
        let (report, _) = run(
            &format!("exact check {host}"),
            &[
                ("app.contract", app.as_bytes()),
                (
                    "app.json",
                    include_bytes!("../../../../apps/hello/app.json"),
                ),
            ],
        );
        let admitted = matches!(host, "web" | "android" | "ios" | "macos" | "windows");
        assert_eq!(report.exit_code, i32::from(!admitted), "{host} {report:?}");
        assert_eq!(
            report
                .findings
                .iter()
                .any(|d| d.message.contains("`compositionstart`") && d.message.contains("`input`")),
            !admitted,
            "{host} {report:?}"
        );
    }
}

#[test]
fn pointer_events_on_a_range_and_the_box_around_it() {
    let app = |handles: &str, around: &str| {
        format!(
            r#"component App:
  state page = 2
  state saved = 2
  action begin:
    page = saved
  action preview(n: number):
    page = n
  action commit(n: number):
    saved = n
  view:
    column {around}:
      input type="range" min=1 max=5 value=page {handles} input=preview change=commit aria-label="Page"
"#
        )
    };
    let press = "pointerdown=begin pointermove=begin pointerup=begin pointercancel=begin";
    let check = |host: &str, source: &str| {
        let (report, _) = run(
            &format!("exact check {host}"),
            &[
                ("app.contract", source.as_bytes()),
                (
                    "app.json",
                    include_bytes!("../../../../apps/hello/app.json"),
                ),
            ],
        );
        (report.exit_code == 0, format!("{:?}", report.findings))
    };
    for host in ["web", "linux", "macos", "ios", "android", "windows"] {
        for source in [app(press, "gap=0"), app("", press)] {
            let (admitted, text) = check(host, &source);
            assert!(admitted, "{host} {text}");
        }
    }
}

#[test]
fn writingsuggestions_on_the_web_apple_hosts_and_windows() {
    let app = br#"component App:
  state answer = ""
  action edit(value: string):
    answer = value
  view:
    column:
      textarea value=answer input=edit writingsuggestions=false placeholder="Answer" aria-label="Answer"
"#;
    for host in ["web", "android", "ios", "macos", "linux", "windows"] {
        let (report, _) = run(
            &format!("exact check {host}"),
            &[
                ("app.contract", app),
                (
                    "app.json",
                    include_bytes!("../../../../apps/hello/app.json"),
                ),
            ],
        );
        let admitted = matches!(host, "web" | "ios" | "macos" | "windows");
        assert_eq!(report.exit_code, i32::from(!admitted), "{host} {report:?}");
        assert_eq!(
            report
                .findings
                .iter()
                .any(|d| d.message.contains("`writingsuggestions`")
                    && d.message.contains("`spellcheck`")),
            !admitted,
            "{host} {report:?}"
        );
    }
}

#[test]
fn writing_tools_belong_to_apple_editors() {
    let app = br#"component App:
  view:
    column:
      input aria-label="Title" -exact-writing-tools=false
      textarea aria-label="Body" writingsuggestions=false -exact-writing-tools=true
"#;
    for host in ["ios", "macos", "web", "android", "linux", "windows"] {
        let (report, _) = run(
            &format!("exact check {host}"),
            &[
                ("app.contract", app),
                (
                    "app.json",
                    include_bytes!("../../../../apps/hello/app.json"),
                ),
            ],
        );
        let apple = matches!(host, "ios" | "macos");
        assert_eq!(report.exit_code, i32::from(!apple), "{host} {report:?}");
        if !apple {
            assert!(
                report
                    .findings
                    .iter()
                    .any(|f| f.message.contains("Remove `-exact-writing-tools`")),
                "{host} {report:?}"
            );
        }
    }
}

#[test]
fn every_host_takes_markdown_commands_for_its_editor() {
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
    for host in ["ios", "macos", "linux", "android", "windows"] {
        let (out, _) = run(&format!("exact check {host}"), &files);
        assert!(out.findings.is_empty(), "{host} {:?}", out.findings);
    }
    // Android links the editor of a Markdown field only for an app that has one.
    let plain = String::from_utf8_lossy(source).replace(r#" markup="markdown""#, "");
    let (out, _) = run("exact check android", &[("app.contract", plain.as_bytes())]);
    let found = finding(&out, "command.format").expect("a command without its field");
    assert!(found.message.contains("this app has none"), "{found:?}");
}

#[test]
fn grapheme_boundary_needs_an_apple_text_limit() {
    let check = |host: &str, field: &str| {
        let source = format!(
            r#"component App:
  state draft = ""
  action edit(value: string):
    draft = value
  view:
    {field} placeholder="Draft" aria-label="Draft" value=draft input=edit -exact-maxlength-boundary="grapheme"
"#
        );
        run(
            &format!("exact check {host}"),
            &[("app.contract", source.as_bytes())],
        )
        .0
        .findings
    };
    for host in ["ios", "macos", "web", "android", "linux", "windows"] {
        let errors = check(host, "textarea maxlength=2");
        if matches!(host, "ios" | "macos") {
            assert!(errors.is_empty(), "{host} {errors:?}");
        } else {
            assert!(
                errors
                    .iter()
                    .any(|f| f.message.contains("Remove `-exact-maxlength-boundary`")),
                "{host} {errors:?}"
            );
        }
    }
    for field in [
        "input",
        "input type=\"number\" maxlength=2",
        "input type=\"email\" multiple=true maxlength=2",
    ] {
        let errors = check("ios", field);
        assert!(
            errors
                .iter()
                .any(|f| f.message.contains("-exact-maxlength-boundary")),
            "{field} {errors:?}"
        );
    }
}

#[test]
fn find_in_textarea_requires_an_apple_editor() {
    for (field, valid) in [
        ("textarea -exact-find=true", true),
        ("textarea -exact-find=false", true),
        ("input -exact-find=true", false),
        ("textarea -exact-find=\"yes\"", false),
    ] {
        let source = format!("component App:\n  state note = \"\"\n  view:\n    {field} placeholder=\"Note\" aria-label=\"Note\" bind=note\n");
        for host in ["ios", "macos", "web", "android", "linux", "windows"] {
            let (out, _) = run(
                &format!("exact check {host}"),
                &[("app.contract", source.as_bytes())],
            );
            if valid && matches!(host, "ios" | "macos") {
                assert!(out.findings.is_empty(), "{host} {field} {:?}", out.findings);
            } else {
                assert!(
                    out.findings
                        .iter()
                        .any(|f| f.message.contains("-exact-find")),
                    "{host} {field} {:?}",
                    out.findings
                );
            }
        }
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
fn a_pan_with_a_condition_on_web_and_apple() {
    let check = |host: &str, pan: &str| {
        let source = format!(
            r#"component App:
  state drawing = false
  state x = 0
  action drag(dx: number, dy: number):
    x = x + dx
  action mode:
    drawing = !drawing
  view:
    column pan={pan}:
      button "Mode" press=mode
      text x.toString()
"#
        );
        let manifest = br#"{"app":{"id":"dev.exact.card","name":"Card"}}"#;
        let files = [
            ("app.contract", source.as_bytes()),
            ("app.json", &manifest[..]),
        ];
        run(&format!("exact check {host}"), &files).0.findings
    };
    let choice = "(drawing ? none : drag)";
    for host in ["web", "ios", "macos", "windows"] {
        let findings = check(host, choice);
        assert!(findings.is_empty(), "{host} {findings:?}");
    }
    assert!(check("android", "drag").is_empty());
    let findings = check("android", choice);
    assert_eq!(findings.len(), 1, "{findings:?}");
    let message = &findings[0].message;
    assert!(
        message.contains(
            "`android` cannot turn a `pan` off with a condition. Name one action in `pan=`"
        ),
        "{message}"
    );
    let findings = check("linux", choice);
    assert!(!findings.is_empty());
    assert!(
        findings.iter().all(|f| !f.message.contains("condition")),
        "{findings:?}"
    );
}

#[test]
fn a_pan_that_starts_at_one_side() {
    let check = |host: &str, start: &str| {
        let source = format!(
            r#"component App:
  state open = false
  state x = 0
  action drag(dx: number, dy: number):
    open = dx > 0
    x = x + dx
  view:
    column pan=drag -exact-pan-start={start}:
      text x.toString()
"#
        );
        let manifest = br#"{"app":{"id":"dev.exact.drawer","name":"Drawer"}}"#;
        let files = [
            ("app.contract", source.as_bytes()),
            ("app.json", &manifest[..]),
        ];
        run(&format!("exact check {host}"), &files).0.findings
    };
    let side = r#""inline-start 20px""#;
    let choice = r#"(open ? "auto" : "right 20.5px")"#;
    for host in ["web", "ios", "macos", "android"] {
        for start in [side, choice, r#""auto""#, r#"(open ? "auto" : "auto")"#] {
            let findings = check(host, start);
            assert!(findings.is_empty(), "{host} {start} {findings:?}");
        }
    }
    let named = |host: &str| {
        let findings = check(host, side);
        findings.iter().any(|f| {
            f.message
                .contains("Remove `-exact-pan-start`, or target web")
        })
    };
    assert!(named("linux") && named("windows"));
    for wrong in [
        "20",
        r#""20px""#,
        r#""start 20px""#,
        r#""left 0px""#,
        r#""left 20px 4px""#,
        r#""left -1px""#,
        r#"(open ? "auto" : x.toString())"#,
    ] {
        let findings = check("web", wrong);
        assert!(
            findings
                .iter()
                .any(|f| f.message.contains("Set `-exact-pan-start` to `auto`")),
            "{wrong} {findings:?}"
        );
    }
}

#[test]
fn an_element_that_stops_the_pan_around_it() {
    let check = |host: &str, part: &str| {
        let source = format!(
            r#"component App:
  state x = 0
  action drag(dx: number, dy: number):
    x = x + dx
  action reset:
    x = 0
  view:
    column pan=drag:
      {part}
"#
        );
        let manifest = br#"{"app":{"id":"dev.exact.panel","name":"Panel"}}"#;
        let files = [
            ("app.contract", source.as_bytes()),
            ("app.json", &manifest[..]),
        ];
        run(&format!("exact check {host}"), &files).0.findings
    };
    for host in ["web", "ios", "macos", "android"] {
        for part in [
            r#"button "Reset" press=reset -exact-pan-start="none""#,
            r#"link "Help" href="https://example.org/help" -exact-pan-start="none""#,
            r#"row -exact-pan-start="none" height=20"#,
            r#"column -exact-pan-start="none" height=20"#,
            r#"box -exact-pan-start=(x > 0 ? "none" : "auto") height=20"#,
        ] {
            let findings = check(host, part);
            assert!(findings.is_empty(), "{host} {part} {findings:?}");
        }
    }
    for (host, part, remedy) in [
        (
            "web",
            r#"scroll -exact-pan-start="none" height=40"#,
            "button or link",
        ),
        (
            "web",
            r#"text "A" -exact-pan-start="none""#,
            "Put this element in a `box`",
        ),
        (
            "web",
            r#"box gesture="tap(taps=2)" dblclick=reset -exact-pan-start="none""#,
            "Put this element in a `box`",
        ),
        (
            "web",
            r#"box pan=drag -exact-pan-start="none""#,
            "write `pan=(off ? none : action)`",
        ),
        (
            "web",
            r#"box -exact-pan-start=(x > 0 ? "none" : "left 9px")"#,
            "needs a layout `pan` handler",
        ),
        (
            "linux",
            r#"box -exact-pan-start="none""#,
            "Remove `-exact-pan-start`, or target web",
        ),
    ] {
        let findings = check(host, part);
        assert!(
            findings.iter().any(|f| f.message.contains(remedy)),
            "{host} {part} {findings:?}"
        );
    }
}

#[test]
fn web_accepts_keyboard_context_but_only_ios_provides_the_accessory() {
    for (attribute, role) in [
        ("-exact-keyboard-context", "definition"),
        ("-exact-keyboard-accessory", "done"),
    ] {
        let source = format!(
            r#"component App:
  state words = ""
  view:
    textarea bind=words placeholder="Words" aria-label="Words" {attribute}="{role}"
"#
        );
        for host in ["ios", "web", "android", "macos", "linux", "windows"] {
            let (report, _) = run(
                &format!("exact check {host}"),
                &[
                    ("app.contract", source.as_bytes()),
                    (
                        "app.json",
                        include_bytes!("../../../../apps/hello/app.json"),
                    ),
                ],
            );
            let accepted =
                host == "ios" || (host == "web" && attribute == "-exact-keyboard-context");
            assert_eq!(report.exit_code, i32::from(!accepted), "{host} {report:?}");
            if !accepted {
                assert!(
                    report
                        .findings
                        .iter()
                        .any(|d| d.message.contains(attribute) && d.message.contains("Omit")),
                    "{host} {report:?}"
                );
            }
        }
    }
}

#[test]
fn pointer_samples_are_available_on_an_ios_or_web_pad() {
    let app = include_bytes!("../../../../apple/tool/tests/gestures/strokes/app.contract");
    for host in ["ios", "web", "macos", "android", "linux", "windows"] {
        let (report, _) = run(
            &format!("exact check {host}"),
            &[
                ("app.contract", app),
                (
                    "app.json",
                    include_bytes!("../../../../apps/hello/app.json"),
                ),
            ],
        );
        let supported = matches!(host, "ios" | "web");
        assert_eq!(report.exit_code, i32::from(!supported), "{host} {report:?}");
        if !supported {
            assert!(
                report
                    .findings
                    .iter()
                    .any(|d| d.message.contains("PointerEvent.samples")
                        && d.message.contains("offsetX")),
                "{host} {report:?}"
            );
        }
    }
}

#[test]
fn select_reports_formats_on_the_web_and_linux() {
    let source = r#"component App:
  state formats = ""
  action remember(s: MarkdownSelection):
    formats = s.formats
  view:
    column:
      textarea aria-label="Draft" value="Some **bold** text." markup="markdown" select=remember
      text formats
"#;
    let plain = source
        .replace(r#" markup="markdown""#, "")
        .replace("s: MarkdownSelection", "e: InputEvent")
        .replace("s.formats", "e.value");
    let check = |host: &str, source: &str| {
        let manifest = include_bytes!("../../../../apps/hello/app.json");
        let files = [
            ("app.contract", source.as_bytes()),
            ("app.json", &manifest[..]),
        ];
        run(&format!("exact check {host}"), &files).0
    };
    for host in ["web", "linux"] {
        let out = check(host, source);
        assert!(out.findings.is_empty(), "{host} {:?}", out.findings);
    }
    let out = check("linux", &plain);
    let found = finding(&out, "handlers.select-target").expect("a plain field reports none");
    let fix = found.expected.as_deref().unwrap();
    assert!(fix.contains(r#"markup="markdown""#), "{found:?}");
    for host in ["ios", "macos", "android"] {
        let out = check(host, source);
        let found = finding(&out, "handlers.event.select").expect(host);
        let fix = found.expected.as_deref().unwrap();
        assert!(fix.contains("The web"), "{host} {found:?}");
    }
    let refused = check("windows", source).findings;
    let mut messages = refused.iter().map(|f| &f.message);
    assert!(
        messages.any(|m| m.contains("event `select`")),
        "{refused:?}"
    );
}

#[test]
fn ios_sends_the_same_pointer_fields_to_hover_touch_and_menu_readers() {
    let source = r#"component App:
  state log = ""
  action over(inside: bool, e: PointerEvent):
    log = `${inside} ${e.target} ${e.movementX} ${e.width} ${e.getModifierState("CapsLock")}`
  action touch(e: PointerEvent):
    log = e.pointerType
  view:
    box id="row" height=60 hover=over pointerdown=touch
"#;
    let forwarded = r#"component App:
  state log = ""
  action over(inside: bool, e: PointerEvent):
    log = e.target
  action read(e: PointerEvent):
    log = e.target
  view:
    column hover=over:
      Pad(onTouch=read)
      Pad(onTouch=read)
component Pad(onTouch: action(PointerEvent)):
  action touch(e: PointerEvent):
    onTouch(e)
  view:
    column height=60 pointerdown=touch
"#;
    let saved = r#"component App:
  state saved: PointerEvent? = none
  state log = ""
  action touch(e: PointerEvent):
    saved = some(e)
  action over(inside: bool, e: PointerEvent):
    log = e.target
  action show:
    log = saved?.target ?? ""
  view:
    column:
      button "Show" press=show
      box id="row" height=60 hover=over pointerdown=touch
"#;
    let during_hover = saved
        .replace("log = e.target\n  action show:\n    ", "")
        .replace("      button \"Show\" press=show\n", "");
    for app in [
        forwarded.to_owned(),
        forwarded.replace("pointerdown", "contextmenu"),
        saved.to_owned(),
        saved.replace("saved?.target", "saved?.pointerType"),
        during_hover.replace("bool, e: PointerEvent", "bool, e: HoverEvent"),
        during_hover,
        source.to_owned(),
        source.replace("e.pointerType", "e.target"),
        source
            .replace("e.pointerType", "e.target")
            .replace("pointerdown", "contextmenu"),
        include_str!("../../../../apple/tool/tests/gestures/touch-facts/app.contract").to_owned(),
    ] {
        let (report, _) = run(
            "exact check ios",
            &[
                ("app.contract", app.as_bytes()),
                (
                    "app.json",
                    include_bytes!("../../../../apps/hello/app.json"),
                ),
            ],
        );
        assert_eq!(report.exit_code, 0, "{app} {report:?}");
    }
}
