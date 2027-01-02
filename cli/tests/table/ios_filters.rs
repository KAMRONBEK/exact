//! What `exact check` says about filters that a native host refuses.
use super::{finding, finding_sites, run};

fn diagnostic_sites<'a>(out: &'a super::Envelope, name: &str) -> Vec<(&'a str, usize)> {
    let error = out
        .findings
        .iter()
        .find(|f| f.message.contains(name))
        .unwrap_or_else(|| panic!("missing {name}: {:?}", out.findings));
    error
        .range
        .iter()
        .chain(error.related.iter().map(|r| &r.range))
        .map(|r| (r.file.as_str(), r.line))
        .collect()
}

#[test]
fn ios_reports_repeated_filter_elements_alongside_other_host_limits() {
    let source = br#"component App:
  state clicks = 0
  action count(event: MouseEvent):
    clicks = event.detail
  view:
    column:
      column id="more" popover="auto" role="menu":
        button "Count" press=count
      dialog aria-label="Count":
        ::backdrop:
          background-color="oklch(0.6 0.2 30)"
        svg:
          filter id="shadow":
            feOffset dy=clicks
            feOffset dy=2
"#;
    let (out, _) = run("exact check ios", &[("app.contract", source)]);
    assert_eq!(
        diagnostic_sites(&out, "`feOffset`"),
        [("app.contract", 14), ("app.contract", 15)]
    );
    assert_eq!(diagnostic_sites(&out, "::backdrop"), [("app.contract", 11)]);
    assert_eq!(
        diagnostic_sites(&out, "MouseEvent.detail"),
        [("app.contract", 8)]
    );
}

#[test]
fn native_checks_locate_filter_elements_across_imports() {
    let entry = br#"use Panel from "./Panel.contract"
component App:
  view:
    column:
      svg:
        filter id="shape":
          feOffset dy=1
      Panel()
"#;
    let panel = r#"component Panel:
  view:
    svg:
      filter id="shade":
        feOffset dy=2
"#;
    for (prefix, sites) in [
        ("", [("Panel.contract", 4), ("app.contract", 6)]),
        ("\n\n\n", [("app.contract", 6), ("Panel.contract", 7)]),
    ] {
        let imported = format!("{prefix}{panel}");
        let files: super::Files = &[
            ("app.contract", entry),
            ("Panel.contract", imported.as_bytes()),
        ];
        for host in ["ios", "android", "macos", "linux"] {
            let (out, _) = run(&format!("exact check {host}"), files);
            assert_eq!(diagnostic_sites(&out, "`filter`"), sites, "{host}");
            assert_eq!(
                diagnostic_sites(&out, "`feOffset`"),
                sites.map(|(file, line)| (file, line + 1)),
                "{host}"
            );
        }
    }
}

const ACCOUNT_MANIFEST: &[u8] = include_bytes!("../../../contract/tests/fixtures/account/app.json");

fn account_filter() -> String {
    include_str!("../../../contract/tests/fixtures/account/app.contract")
        .replace(
            "component Notebook:",
            "component Notebook:\n  state query = \" \"",
        )
        .replace(
            "text profile.subject",
            "text profile.subject filter=(query.trim())",
        )
}

#[test]
fn ios_locates_a_refused_filter_in_an_account_collection() {
    let manifest = ACCOUNT_MANIFEST;
    let source = account_filter();
    let files = [("app.contract", source.as_bytes()), ("app.json", manifest)];
    let (out, _) = run("exact check ios", &files);
    let error = finding(&out, "style-binding.computed").expect("filter refusal");
    let range = error.range.as_ref().unwrap();
    assert_eq!(&source[range.start..range.end], "filter");
    assert!(error.expected.as_deref().unwrap().contains("blur(4px)"));
    let mixed = source.replace("column:", "column display=query:");
    let (out, _) = run(
        "exact check ios",
        &[("app.contract", mixed.as_bytes()), ("app.json", manifest)],
    );
    let mut errors = out
        .findings
        .iter()
        .filter(|f| f.actual.as_deref() == Some("style-binding.computed"));
    for (name, example) in [("display", "display="), ("filter", "blur(4px)")] {
        let finding = errors
            .next()
            .unwrap_or_else(|| panic!("{:?}", out.findings));
        let range = finding.range.as_ref().unwrap();
        assert_eq!(&mixed[range.start..range.end], name);
        assert!(finding.expected.as_deref().unwrap().contains(example));
        assert!(finding.message.contains(name));
        assert!(!finding.message.contains("format-7"));
    }
    assert!(errors.next().is_none());
    let mixed = source.replace(
        "filter=(query.trim())",
        "filter=(query.trim())\n        text \"Lake\" filter=\"contrast(1.5)\"",
    );
    let (out, _) = run(
        "exact check ios",
        &[("app.contract", mixed.as_bytes()), ("app.json", manifest)],
    );
    assert_eq!(out.findings.len(), 2, "{:?}", out.findings);
    for (key, declaration) in [
        ("style-binding.computed", "filter=(query.trim())"),
        ("value.style.filter", r#"filter="contrast(1.5)""#),
    ] {
        let error = finding(&out, key).unwrap();
        let range = error.range.as_ref().unwrap();
        assert_eq!(range.start, mixed.find(declaration).unwrap());
        assert_eq!(&mixed[range.start..range.end], "filter");
        assert!(error.expected.as_deref().unwrap().contains("64px"));
    }
    let mixed = source.replace(
        "filter=(query.trim())",
        r#"filter=(query.trim())
        text "Sky" background-image=(query.trim())
        view color-scheme=(query.trim())
        button "Sync" refresh=signIn"#,
    );
    let (out, _) = run(
        "exact check ios",
        &[("app.contract", mixed.as_bytes()), ("app.json", manifest)],
    );
    assert_eq!(out.findings.len(), 4, "{:?}", out.findings);
    for (name, key, hint) in [
        ("filter", "style-binding.computed", "blur(4px)"),
        ("background-image", "value.style.background_image", "view"),
        ("color-scheme", "style-binding.computed", "color-scheme="),
        ("refresh", "handlers.refresh-target", "scroll"),
    ] {
        let error = out
            .findings
            .iter()
            .find(|f| {
                f.range
                    .as_ref()
                    .is_some_and(|r| &mixed[r.start..r.end] == name)
            })
            .unwrap_or_else(|| panic!("{name}: {:?}", out.findings));
        assert_eq!(error.actual.as_deref(), Some(key));
        assert!(
            error.expected.as_deref().unwrap().contains(hint),
            "{error:?}"
        );
        assert!(!error.message.contains("format-7"));
    }
    let fixed = source.replace(
        "query.trim()",
        r#"query.trim().isEmpty() ? "none" : "blur(4px)""#,
    );
    let (out, _) = run(
        "exact check ios",
        &[("app.contract", fixed.as_bytes()), ("app.json", manifest)],
    );
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}

#[test]
fn ios_locates_unsupported_overloads_styles_and_events_beside_an_account_filter() {
    use exact_apple_tool::{build, Failure};

    let source = account_filter()
        .replace(
            "column:",
            r#"column id="status" wheel=turned:
      input id="query" value=query input=typeTitle aria-label="Colors""#,
        )
        .replace(
            "  action signIn:",
            r#"  action turned(event: WheelEvent):
    query = `${event.deltaY}`
  action typeTitle(v: string):
    query = v
  action signIn:
    openURL("https://example.com/")
    openURL("https://example.com/", "status")
    setSelectionRange("query", 1, 3)
    setSelectionRange("query", 1, 3, "backward")"#,
        );
    let files = [
        ("app.contract", source.as_bytes()),
        ("app.json", ACCOUNT_MANIFEST),
    ];
    let (checked, _) = run("exact check ios", &files);
    let app = super::Scratch::new(&files);
    let options = build::Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let error = build::build_app_from(options, "account", &app.0.join("app.contract")).unwrap_err();
    let Failure::Admission(archive) = error else {
        panic!("{error:?}");
    };
    for findings in [&checked.findings, &archive] {
        assert_eq!(findings.len(), 4, "{findings:?}");
        for (key, name) in [
            ("command.openURL.reply", "openURL"),
            ("command.setSelectionRange.direction", "setSelectionRange"),
            ("style-binding.computed", "filter"),
            ("handlers.event.wheel", "wheel"),
        ] {
            let found = findings
                .iter()
                .find(|f| f.actual.as_deref() == Some(key))
                .unwrap();
            let range = found.range.as_ref().unwrap_or_else(|| panic!("{found:?}"));
            assert_eq!(range.start, source.rfind(name).unwrap());
            assert_eq!(&source[range.start..range.end], name);
            assert!(found.related.is_empty());
        }
    }
}

#[test]
fn ios_distinguishes_an_invalid_filter_from_an_unsupported_surface() {
    let source = r##"component App:
  state query = "none"
  view:
    column:
      text "Lake" filter="contrast(1.5)"
      text "Sea" background-color="light-dark(#ff0000, #000000)" filter="blur(4px)"
      view color-scheme=(query.trim())
"##;
    let (out, _) = run("exact check ios", &[("app.contract", source.as_bytes())]);
    assert_eq!(out.findings.len(), 3, "{:?}", out.findings);
    let scheme = finding(&out, "style-binding.computed").unwrap();
    assert_eq!(scheme.range.as_ref().unwrap().line, 7);
    assert!(scheme
        .expected
        .as_deref()
        .unwrap()
        .contains("color-scheme="));
    for (line, hint, wrong) in [(5, "64px", "wrapper"), (6, "wrapper", "64px")] {
        let error = out
            .findings
            .iter()
            .find(|err| err.range.as_ref().is_some_and(|range| range.line == line))
            .unwrap();
        assert_eq!(error.actual.as_deref(), Some("value.style.filter"));
        let cause = if line == 5 {
            "unsupported filter value"
        } else {
            "cannot draw this foreground blur"
        };
        assert!(error.message.contains(cause), "{error:?}");
        let advice = error.expected.as_deref().unwrap();
        assert!(advice.contains(hint) && !advice.contains(wrong), "{advice}");
    }
}

#[test]
fn ios_explains_where_to_put_a_blurred_box_margin() {
    let source = "component App:\n  view:\n    column margin-top=5 filter=\"blur(3px)\"\n";
    let out = run("exact check ios", &[("app.contract", source.as_bytes())]).0;
    let error = finding(&out, "value.style.filter").unwrap();
    assert!(error.message.contains("parent"), "{error:?}");
}

#[test]
fn ios_locates_a_refused_filter_and_accepts_the_suggested_blur() {
    let source = r#"component App:
  state query = " "
  view:
    column:
      text "Lake" filter=(query.trim().isEmpty() ? "none" : "blur(65px)")
"#;
    let check = |src: &str| run("exact check ios", &[("app.contract", src.as_bytes())]).0;
    let key = "style-binding.computed";
    let repair = r#"filter=(query.trim().isEmpty() ? "none" : "blur(4px)")"#;
    for refused in [
        source.to_owned(),
        source.replace(r#""blur(65px)""#, "query.trim()"),
        source
            .replace(
                "  state query",
                "  state names: string[] = []\n  state query",
            )
            .replace("query.trim().isEmpty()", "names.isEmpty()")
            .replace("blur(65px)", "blur(2px)"),
    ] {
        let out = check(&refused);
        let error = finding(&out, key).unwrap();
        let range = error.range.as_ref().unwrap();
        assert_eq!(&refused[range.start..range.end], "filter");
        assert!(error.message.contains("filter"), "{error:?}");
        assert!(
            error
                .expected
                .as_deref()
                .is_some_and(|s| s.contains(repair)),
            "{error:?}"
        );
        let fixed = format!("{}{repair}\n", &refused[..range.start]);
        assert_eq!(check(&fixed).exit_code, 0);
    }
    check_filter_and_other_repair(
        &source.replace("column:", "column display=query:"),
        "display",
        "display=",
    );
    for condition in [
        r#"query.trim().isEmpty() ? "none" : query.trim()"#,
        r#"names.isEmpty() ? "none" : "blur(2px)""#,
    ] {
        let two = source.replace("  view:", "  state names: string[] = []\n  view:");
        let out = check(&format!(
            "{two}      if false:\n        text \"Peak\" filter=({condition})\n"
        ));
        assert_eq!(
            finding_sites(&out, key),
            [("app.contract", 6), ("app.contract", 8)]
        );
        assert!(finding(&out, key)
            .unwrap()
            .expected
            .as_deref()
            .unwrap()
            .contains(repair));
    }
}

#[test]
fn ios_reports_the_open_scheme_and_filter_with_their_own_repairs() {
    let source = r#"component App:
  state query = "none"
  state x = 1
  view:
    column:
      if false:
        text "Lake" color-scheme=(query.trim()) opacity=(x / 2)
        text "Peak" filter=(query.trim())
"#;
    check_filter_and_other_repair(source, "color-scheme", "color-scheme=");
}

#[test]
fn ios_keeps_a_sibling_paint_when_the_host_refuses_a_filter() {
    let source = br#"component App:
  state query = "none"
  view:
    column filter=(query.trim()):
      view color-scheme=(query.trim())
"#;
    let (out, _) = run("exact check ios", &[("app.contract", source)]);
    assert_eq!(
        finding_sites(&out, "style-binding.computed"),
        [("app.contract", 5)]
    );
    let paint = finding(&out, "style-binding.computed").unwrap();
    assert!(paint.expected.as_deref().unwrap().contains("color-scheme="));
    assert_eq!(out.findings.len(), 2, "{:?}", out.findings);
}

#[test]
fn ios_suggests_a_literal_blur_only_on_a_surface_that_can_draw_it() {
    let source = r##"component App:
  state query = "none"
  state names: string[] = []
  view:
    column:
      text "Lake" background-color="#ff0000" filter=(query.trim())
      text "Sea" filter=(query.trim())
"##;
    for condition in ["query.trim()", r#"names.isEmpty() ? "none" : "blur(2px)""#] {
        let src = source.replace("query.trim()", condition);
        let (out, _) = run("exact check ios", &[("app.contract", src.as_bytes())]);
        let key = "value.style.filter";
        assert_eq!(finding_sites(&out, key), [("app.contract", 6)]);
        let computed = "style-binding.computed";
        assert_eq!(finding_sites(&out, computed), [("app.contract", 7)]);
        let advice = |key| finding(&out, key).unwrap().expected.as_deref().unwrap();
        assert!(advice(key).contains("standalone"));
        assert!(advice(computed).contains("blur(4px)"));
    }
}

#[test]
fn ios_keeps_filter_guidance_after_extracting_a_percentage_repair() {
    let source = r#"component App:
  state wide = false
  state query = " "
  view:
    row(width=300):
      column(width=wide ? "50%" : "33.333%", height=8)
      text "Lake" filter=(query.trim())
"#;
    check_filter_and_other_repair(source, "width", "33.33%");
}

fn check_filter_and_other_repair(source: &str, other: &str, example: &str) {
    let out = run("exact check ios", &[("app.contract", source.as_bytes())]).0;
    let repairs: Vec<_> = out
        .findings
        .iter()
        .filter(|f| f.actual.as_deref() == Some("style-binding.computed"))
        .map(|f| {
            let r = f.range.as_ref().unwrap();
            (
                &source[r.start..r.end],
                f.expected.as_deref().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(repairs.len(), 2, "{:?}", out.findings);
    for (style, hint) in [(other, example), ("filter", "blur(4px)")] {
        assert!(
            repairs
                .iter()
                .any(|&(name, text)| name == style && text.contains(hint)),
            "{repairs:?}"
        );
    }
    assert!(finding(&out, "regions.style-binding.computed").is_none());
}

#[test]
fn ios_does_not_suggest_literal_values_for_an_unsupported_style() {
    let source = r##"component App:
  state mode = "antialiased"
  state query = "none"
  view:
    column:
      text "Action" -webkit-font-smoothing=(mode.trim())
      text "Lake" filter=(query.trim())
"##;
    let out = run("exact check ios", &[("app.contract", source.as_bytes())]).0;
    assert_eq!(out.findings.len(), 2, "{:?}", out.findings);
    assert_eq!(
        finding_sites(&out, "host.ios.node.1.style.font_smoothing"),
        [("app.contract", 6)]
    );
    assert_eq!(
        finding_sites(&out, "style-binding.computed"),
        [("app.contract", 7)]
    );
}

#[test]
fn ios_names_each_computed_paint_beside_a_canvas() {
    let source = br#"component App:
  state query = "none"
  view:
    column:
      text "Lake" filter=(query.trim())
      canvas surface=rectangle(2) width=100 height=100
      view background-image=(query.trim())
"#;
    let (out, _) = run(
        "exact check ios",
        &[("app.contract", source), ("data/Cargo.toml", b"")],
    );
    let computed: Vec<_> = out
        .findings
        .iter()
        .filter(|f| f.actual.as_deref() == Some("style-binding.computed"))
        .map(|f| (f.range.as_ref().unwrap().line, f.message.as_str()))
        .collect();
    assert_eq!(computed.iter().map(|f| f.0).collect::<Vec<_>>(), [5, 7]);
    assert!(
        computed[1].1.contains("background-image"),
        "{:?}",
        out.findings
    );
    assert_eq!(out.findings.len(), 2, "{:?}", out.findings);
}

/// One `rotate` declaration sets an angle and an axis, and the host refuses both.
#[test]
fn a_refused_rotate_is_named_once() {
    let check = |host: &str, row: &str| {
        let source = format!(
            r#"component App:
  state angle = "45deg"
  view:
    column:
      {row}
"#
        );
        let command = format!("exact check {host}");
        let out = run(&command, &[("app.contract", source.as_bytes())]).0;
        let keys = out.findings.iter().map(|f| f.actual.clone().unwrap());
        keys.collect::<Vec<_>>()
    };
    for host in ["ios", "android", "macos"] {
        let keys = check(host, r#"text "Turn" rotate=angle"#);
        assert_eq!(keys, ["value.style.rotate"], "{host}");
    }
}

#[test]
fn ios_keeps_independent_paint_repairs_at_their_own_sites() {
    let check = |styles: &str| {
        let source = format!(
            r#"component App:
  state query = "none"
  view:
    column:
      text "Lake" filter=(query.trim())
      {styles}
"#
        );
        run("exact check ios", &[("app.contract", source.as_bytes())]).0
    };
    let computed = "style-binding.computed";
    let image = r#"background-image=(query.trim())"#;
    let scheme = "color-scheme=(query.trim())";
    for (first, second, key) in [
        (
            format!(r#"text "Sky" {image}"#),
            format!("view {image}"),
            "value.style.background_image",
        ),
        (
            "view rotate=(query.trim())".into(),
            format!("view {scheme}"),
            "value.style.rotate",
        ),
        (
            "view transform-origin=(query.trim())".into(),
            format!("view {scheme}"),
            "value.style.transform_origin",
        ),
    ] {
        let out = check(&format!("{first}\n      {second}"));
        assert_eq!(finding_sites(&out, key), [("app.contract", 6)]);
        let lines: Vec<_> = out
            .findings
            .iter()
            .filter(|f| f.actual.as_deref() == Some(computed))
            .map(|f| f.range.as_ref().unwrap().line)
            .collect();
        assert_eq!(lines, [5, 7], "{key}");
    }
    let mixed = check(&format!("view display=(query.trim())\n      view {scheme}"));
    assert_eq!(mixed.findings.len(), 3, "{:?}", mixed.findings);
    for (line, hint) in [(5, "blur(4px)"), (6, "display="), (7, "color-scheme=")] {
        let error = mixed
            .findings
            .iter()
            .find(|f| f.range.as_ref().is_some_and(|r| r.line == line))
            .unwrap_or_else(|| panic!("line {line}: {:?}", mixed.findings));
        assert_eq!(error.actual.as_deref(), Some(computed));
        assert!(
            error.expected.as_deref().unwrap().contains(hint),
            "{error:?}"
        );
        assert!(error.related.is_empty());
    }
}

#[test]
fn ios_accepts_a_shared_filter_and_marks_a_bad_arm_once() {
    let source = r#"component App:
  state term = "Lake"
  view:
    column:
      Panel(query=" ")
      Panel(query=term)
component Panel(query: string):
  view:
    text "Lake" filter=(query.trim().isEmpty() ? "none" : "blur(2px)")
"#;
    let check = |src: &str| run("exact check ios", &[("app.contract", src.as_bytes())]).0;
    let bad = check(&source.replace("blur(2px)", "blur(65px)"));
    assert_eq!(
        finding_sites(&bad, "style-binding.computed"),
        [("app.contract", 9)]
    );
    assert!(
        finding(&bad, "regions.style-binding.computed").is_none(),
        "{:?}",
        bad.findings
    );
    assert_eq!(check(source).exit_code, 0);
}

#[test]
fn a_filter_and_a_missing_module_keep_their_own_declarations() {
    use exact_apple_tool::{build, Failure};

    let source = r#"use PartitionSummary, listPartitions as browse from "@exact/webview"
component App:
  state query = "none"
  mutation saved as shape PartitionSummary[]
  action record:
    send saved = browse()
  action repeatRecord:
    send saved = browse()
  view:
    column:
      text "Lake" filter=(query.trim())
      button "Record" press=record
      button "Again" press=repeatRecord
"#;
    let manifest = br#"{"app":{"id":"org.exact.test","name":"Test"},
        "packages":["@exact/webview"],"grants":["webview.partition.admin","webview.partition.attach"]}"#;
    let app = super::Scratch::new(&[("app.contract", source.as_bytes()), ("app.json", manifest)]);
    let options = build::Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let error =
        build::build_app_from(options, "recorder", &app.0.join("app.contract")).unwrap_err();
    let Failure::Admission(findings) = error else {
        panic!("{error:?}");
    };
    for (key, name) in [
        ("style-binding.computed", "filter"),
        ("modules.send", "browse"),
        ("send.modules", "browse"),
        ("completion.modules", "browse"),
    ] {
        let mut matching = findings.iter().filter(|f| f.actual.as_deref() == Some(key));
        let first = matching
            .next()
            .unwrap_or_else(|| panic!("{key}: {findings:?}"));
        assert!(matching.next().is_none(), "{key}: {findings:?}");
        let sites: Vec<_> = first
            .range
            .iter()
            .chain(first.related.iter().map(|r| &r.range))
            .map(|r| (r.line, &source[r.start..r.end]))
            .collect();
        if name == "filter" {
            assert_eq!(sites, [(11, name)]);
        } else {
            assert_eq!(sites, [(6, name), (8, name)], "{key}");
        }
    }
}

/// The angles are right, so advice about angles would send the author the wrong way.
#[test]
fn a_rotation_whose_condition_the_host_cannot_follow_names_the_condition() {
    let source = r#"component App:
  state folded = "|a|"
  state angle = "45deg"
  derive shut = folded.includes("|a|")
  view:
    column:
      text "Turn" rotate=(shut ? "0deg" : "90deg")
"#;
    let repaired = source.replace(
        r#"      text "Turn" rotate=(shut ? "0deg" : "90deg")"#,
        r#"      if shut:
        text "Turn"
      else:
        text "Turn" rotate="90deg""#,
    );
    let mixed = format!("{source}      text \"Turn\" rotate=angle\n");
    for host in ["ios", "android"] {
        let hint = |source: &str| {
            let command = format!("exact check {host}");
            let (out, _) = run(&command, &[("app.contract", source.as_bytes())]);
            finding(&out, "value.style.rotate")?.expected.clone()
        };
        let condition = |hint: &Option<String>| {
            let text = hint.as_deref().unwrap_or_default();
            text.contains("`includes()`") && text.contains("`if` and `else`")
        };
        let found = hint(source);
        assert!(condition(&found), "{host}: {found:?}");
        assert_eq!(hint(&repaired), None, "{host}");
        let both = hint(&mixed);
        assert!(!condition(&both), "{host}: {both:?}");
    }
}

#[test]
fn only_apple_editors_choose_a_line_at_a_wrap() {
    let source = br#"component App:
  state draft = "alpha beta gamma"
  action restore:
    focus("note")
    setSelectionRange("note", 6, 6, affinity="upstream")
    setSelectionRange("note", 6, 6, affinity="downstream")
  view:
    column:
      textarea id="note" bind=draft aria-label="Note"
      button "Restore" press=restore
"#;
    for host in ["ios", "macos", "web", "android", "linux", "windows"] {
        let (out, _) = run(&format!("exact check {host}"), &[("app.contract", source)]);
        if matches!(host, "ios" | "macos") {
            assert!(out.findings.is_empty(), "{host}: {:?}", out.findings);
        } else {
            assert_eq!(
                diagnostic_sites(&out, "affinity"),
                [("app.contract", 5), ("app.contract", 6)],
                "{host}"
            );
        }
    }
}
