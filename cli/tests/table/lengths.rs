use super::{finding, finding_sites, run};

#[test]
fn native_checks_locate_unlinked_box_calculations_and_accept_the_repair() {
    for (property, expression, repair, hint) in [
        ("width", "min(${n}px, 0)", "min(${n}px, 0px)", "0px"),
        ("left", "calc(${a}% - ${n}px)", "calc(50% - ${n}px)", "one"),
        (
            "top",
            "calc(50% - ${n == 2}px)",
            "calc(50% - ${n}px)",
            "numeric",
        ),
        (
            "height",
            "calc(${a}% - ${(n == 2 ? 8 : 10)}px)",
            "calc(50% - ${(n == 2 ? 8 : 10)}px)",
            "one",
        ),
        ("max-height", "max(1rem, ${n}em)", "max(1rem, ${n}px)", "px"),
    ] {
        let source = format!("component App:\n  state a = 50\n  state n = 2\n  view:\n    view position=\"absolute\" {property}=`{expression}`\n");
        for host in ["ios", "macos", "android"] {
            let command = format!("exact check {host}");
            let check = |s: &str| run(&command, &[("app.contract", s.as_bytes())]).0;
            let out = check(&source);
            assert_eq!(out.exit_code, 1, "{host} {expression}");
            assert_eq!(out.result["errors"], 1, "{host} {:?}", out.findings);
            let key = format!("style.{property}");
            assert_eq!(finding_sites(&out, &key), [("app.contract", 5)]);
            let problem = finding(&out, &key).unwrap();
            assert!(problem
                .message
                .contains(expression.split_once('(').unwrap().0));
            assert!(problem.expected.as_deref().unwrap().contains(hint));
            let fixed = check(&source.replace(expression, repair));
            assert_eq!(fixed.exit_code, 0, "{:?}", fixed.findings);
        }
    }
}

#[test]
fn account_collections_report_each_bad_length_at_its_binding() {
    let source = include_str!("../../../contract/tests/fixtures/account/app.contract").replace(
        "  view:\n    column:",
        "  state query = \"none\"\n  state size = 2\n  view:\n    column:\n      view width=`min(${size}px, 0)` height=`calc(${size}% - ${size}px)`\n      text \"Lake\" filter=(query.trim())",
    );
    let manifest = include_bytes!("../../../contract/tests/fixtures/account/app.json");
    for host in ["ios", "macos"] {
        let (out, _) = run(
            &format!("exact check {host}"),
            &[("app.contract", source.as_bytes()), ("app.json", manifest)],
        );
        for key in ["style.width", "style.height"] {
            assert_eq!(
                finding_sites(&out, key),
                [("app.contract", 44)],
                "{host} {key}"
            );
        }
        assert!(
            out.findings.iter().any(|d| d.message.contains("filter")),
            "{host} {:?}",
            out.findings
        );
    }
}

#[test]
fn a_bad_length_keeps_independent_paint_refusals() {
    let source = r#"component App:
  state n = 2
  state scheme = "dark"
  view:
    view width=`min(${n}px, 0)` color-scheme=(scheme.trim())
"#;
    let (out, _) = run("exact check ios", &[("app.contract", source.as_bytes())]);
    assert_eq!(finding_sites(&out, "style.width"), [("app.contract", 5)]);
    assert_eq!(
        finding_sites(&out, "style-binding.computed"),
        [("app.contract", 5)]
    );
}

#[test]
fn invalid_returned_calculations_point_to_each_binding() {
    let source = r#"fn guarded(a: bool, b: bool, x: number) -> string = a && b ? `calc(50% - ${a}px)` : `calc(25% - ${x}px)`
fn localGuard(x: number, a: bool, b: bool) -> string:
  let y = x == 1
  a && b ? `calc(50% - ${x}px)` : `calc(25% - ${y}px)`
fn matched(x: number, opt: number?) -> string:
  let y = x + 1
  match opt { case some(v) => v > 0 && y > 0 ? `calc(50% - ${v == 1}px)` : "12px", case none => `calc(25% - ${y}px)` }
fn second(n: number, size: string) -> string = size
fn nested(x: number) -> string:
  let first = "10px"
  let size = `calc(50% - ${x == 1}px)`
  size
fn selected(size: string, a: bool, b: bool) -> string = a && b ? size : "10px"
component App:
  state n = 2
  state opt: number? = some(4)
  view:
    column:
      view width=guarded(n > 0, n < 10, n)
      view width=localGuard(n, n > 0, n < 10)
      view width=matched(n, opt)
      view width=second(n, `calc(50% - ${n == 1}px)`)
      view width=nested(n)
      view width=selected(`calc(50% - ${n == 1}px)`, n > 0, n < 10)
"#;
    for host in ["ios", "macos", "android"] {
        let (out, _) = run(
            &format!("exact check {host}"),
            &[("app.contract", source.as_bytes())],
        );
        let sites: Vec<_> = out
            .findings
            .iter()
            .filter(|f| f.actual.as_deref() == Some("style.width") && f.message.contains("calc()"))
            .map(|f| {
                let r = f.range.as_ref().unwrap();
                assert_eq!(&source[r.start..r.end], "width");
                r.line
            })
            .collect();
        assert_eq!(sites, [19, 20, 21, 22, 23, 24], "{host}");
    }
}

#[test]
fn a_filtered_row_predicate_does_not_supply_a_length() {
    let source = r#"type Row = { gap: number, msg: string }
component App:
  state rows: Row[2] = [Row(gap=2, msg="Hi")]
  view:
    column:
      for outer in rows key=outer.gap:
        for item in rows.filter(r => r.gap == outer.gap) key=item.gap:
          view width=(item.msg == "calc(2% - 2px)" ? "15px" : "20px")
"#;
    let (out, _) = run("exact check ios", &[("app.contract", source.as_bytes())]);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}

#[test]
fn row_calculations_reach_nested_filters_and_shared_component_props() {
    let source = r#"type Row = { gap: number }
component App:
  state rows: Row[2] = [Row(gap=2)]
  view:
    column:
      Pane(w="20px")
      for outer in rows key=outer.gap:
        Pane(w=`min(${outer.gap}px, 0)`)
        for item in rows.filter(r => r.gap == outer.gap) key=item.gap:
          view height=`min(${item.gap}px, 0)`
component Pane(w: string):
  state size = w
  view:
    view width=size
"#;
    for host in ["ios", "macos", "android"] {
        let command = format!("exact check {host}");
        let check = |s: &str| run(&command, &[("app.contract", s.as_bytes())]).0;
        let out = check(source);
        for (key, line) in [("style.width", 14), ("style.height", 10)] {
            assert_eq!(
                finding_sites(&out, key),
                [("app.contract", line)],
                "{host} {key}"
            );
        }
        assert_eq!(check(&source.replace(", 0)", ", 0px)")).exit_code, 0);
    }
}

#[test]
fn closed_length_choices_keep_literal_validation() {
    let source = r#"component App:
  state flag = true
  derive size = flag ? "min(10px, 0)" : "20px"
  view:
    view width=size
"#;
    for host in ["ios", "macos", "android"] {
        let (out, _) = run(
            &format!("exact check {host}"),
            &[("app.contract", source.as_bytes())],
        );
        assert_eq!(out.exit_code, 0, "{host} {:?}", out.findings);
    }
}

#[test]
fn native_checks_locate_one_length_error_per_authored_property() {
    let source = r#"component App:
  state n = 2
  state size = "min(8px, 0)"
  action resize:
    size = `${n}px`
  view:
    column padding=`min(${n}px, 0)`:
      view width=size
      view width=(size == "min(8px, 0)" ? "8px" : size)
      view width=`calc(${n}% - ${n}px)` height=`calc(${n}% - ${n}px)`
"#;
    for command in [
        "exact check ios",
        "exact check android",
        "exact check macos",
        "exact build ios --release --plan",
        "exact build android --release --plan",
    ] {
        let (out, _) = run(command, &[("app.contract", source.as_bytes())]);
        let sites: Vec<_> = out
            .findings
            .iter()
            .map(|f| {
                assert!(f.expected.as_deref().unwrap().contains("0px"));
                let r = f.range.as_ref().unwrap();
                (r.line, &source[r.start..r.end])
            })
            .collect();
        assert_eq!(
            sites,
            [(7, "padding"), (8, "width"), (10, "width"), (10, "height")],
            "{command}"
        );
    }
}

#[test]
fn writing_mode_requires_a_vertical_text_presenter() {
    let source = r#"style Vertical:
  writing-mode="vertical-rl"
style Plain:
  font-size=20
component App:
  state book = true
  view:
    column:
      text "「今日は、ABCを読む。」" lang="ja" height=130 writing-mode="vertical-rl"
      text "Font size" writing-mode="horizontal-tb"
      text "First" class=Vertical
      text "Second" class=Vertical
      text "Sample" class=(book ? Vertical : Plain)
"#;
    let files = [
        ("app.contract", source.as_bytes()),
        (
            "app.json",
            br#"{"name":"Preview","app":{"name":"Preview","id":"example.preview"}}"#,
        ),
    ];
    let (web, _) = run("exact check web", &files);
    assert_eq!(web.exit_code, 0, "{:?}", web.findings);
    for host in ["ios", "macos", "android", "linux", "windows"] {
        let (out, _) = run(&format!("exact check {host}"), &files);
        assert_eq!(out.exit_code, 1, "{host}");
        let sites: Vec<_> = out
            .findings
            .iter()
            .filter(|f| f.message.contains("writing-mode") && f.message.contains("horizontal"))
            .map(|f| {
                let uses: Vec<_> = f.related.iter().map(|r| r.range.line).collect();
                (f.range.as_ref().unwrap().line, uses)
            })
            .collect();
        assert_eq!(
            sites,
            [(2, vec![11, 12, 13]), (9, vec![]), (10, vec![])],
            "{host} {:?}",
            out.findings
        );
    }
}

#[test]
fn writing_mode_preview_names_the_property_and_repair() {
    let source = b"component App:\n  view:\n    text \"A\" writing-mode=\"horizontal-tb\"\n";
    let (out, _) = run("exact check --strict", &[("app.contract", source)]);
    let error = finding(&out, "style.writing_mode").unwrap();
    assert!(error
        .expected
        .as_deref()
        .unwrap()
        .contains("Remove `writing-mode`"));
}

#[test]
fn a_refused_text_fit_names_the_styles_that_cut_a_line_off() {
    for (text, refused) in [
        (r#""A""#, true),
        (r#""A" white-space="nowrap""#, false),
        (r#""*A*" markup="markdown" white-space="nowrap""#, true),
    ] {
        let source = format!("component App:\n  view:\n    text {text} text-fit=\"shrink 90%\"\n");
        let (out, _) = run(
            "exact check --strict",
            &[("app.contract", source.as_bytes())],
        );
        let error = finding(&out, "value.style.fit");
        assert_eq!(error.is_some(), refused, "{text}");
        if let Some(error) = error {
            let repair = error.expected.as_deref().unwrap();
            assert!(repair.contains(r#"text-overflow="ellipsis""#), "{repair}");
        }
    }
}
