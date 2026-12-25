use exact_static_web::{build, Build};
fn publication(source: &str) -> (tempfile::TempDir, exact_op::Envelope) {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(
        temp.path().join("app.json"),
        include_str!("../../apps/web-fixture/value-projections/app.json"),
    )
    .unwrap();
    std::fs::write(temp.path().join("app.contract"), source).unwrap();
    let result = build(&Build {
        app: temp.path().into(),
        out: temp.path().join("site"),
        development: false,
        fragment: None,
    });
    (temp, result)
}
#[test]
fn authored_font_marker_is_already_resolved_into_style_rows() {
    let source = include_str!("../../apps/web-fixture/value-projections/app.contract")
        .replace("calc(50% + 6px)", "50%");
    let (temp, result) = publication(&source);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(temp.path().join("site/index.html")).unwrap();
    assert!(html.contains("font-size:") && !html.contains("<script"));
}
#[test]
fn percent_plus_points_is_printed_as_the_same_css_calculation() {
    let source = include_str!("../../apps/web-fixture/value-projections/app.contract")
        .replace(" font=\"-exact-body\"", "");
    let (temp, result) = publication(&source);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(temp.path().join("site/index.html")).unwrap();
    assert!(html.contains("left:calc(50% + 6px)") && !html.contains("<script"));
}
/// The browser resolves `lh` from the line height of the element itself.
#[test]
fn a_length_in_lines_is_printed_in_lines() {
    let (temp, result) = publication(
        "component App\n  view\n    text \"Bone\" min-height=\"2lh\" padding-top=\"calc(1lh + 4px)\"\n",
    );
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(temp.path().join("site/index.html")).unwrap();
    for row in ["min-height:calc(2lh)", "padding-top:calc(1lh + 4px)"] {
        assert!(html.contains(row), "{row}: {html}");
    }
}
#[test]
fn constant_value_projections_publish() {
    let (temp, result) = publication(include_str!(
        "../../apps/web-fixture/value-projections/app.contract"
    ));
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    if let Some(path) = std::env::var_os("EXACT_PROJECTIONS_PAGE") {
        std::fs::copy(temp.path().join("site/index.html"), path).unwrap();
    }
}

#[test]
fn a_shrinking_text_keeps_the_overflow_for_a_browser_without_text_fit() {
    let (temp, result) = publication(
        r#"component App:
  state tight = false
  action change:
    tight = !tight
  view:
    column:
      text "Wednesday" testId="fixed" white-space="nowrap" text-fit="shrink 62.5%" overflow="hidden" text-overflow="ellipsis"
      text "Wednesday" testId="bound" text-fit=(tight ? "shrink 90%" : "none")
      button "Change" press=change
"#,
    );
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(temp.path().join("site/index.html")).unwrap();
    for style in [
        "text-fit:shrink 62.5%",
        "text-overflow:ellipsis",
        "text-fit:none",
        "shrink 90%",
    ] {
        assert!(html.contains(style), "{style}: {html}");
    }
}
