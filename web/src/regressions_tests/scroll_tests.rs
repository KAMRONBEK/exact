//! Scroll attributes of the native hosts, and the scrollers a route restores.
use super::*;

#[test]
fn keyboard_dismiss_mode_is_inert_on_static_and_live_web() {
    use exact_kernel_style::{PropId, PropValue};

    assert!(matches!(
        projection::props::disposition(PropId::KeyboardDismissMode),
        projection::props::Disposition::Inert(_)
    ));
    assert_eq!(
        projection::props::attribute(
            None,
            PropId::KeyboardDismissMode,
            &PropValue::Str("interactive".into()),
            "div",
            projection::nodes::HTML,
        )
        .unwrap(),
        ""
    );

    let (_base_dir, mut base_req) = fixture(
        "component App:\n  state mode = \"interactive\"\n  view:\n    column height=300:\n      scroll flex=1:\n        text \"Body\"\n      list listStyle=\"none\" height=120:\n        text \"Row\"\n",
    );
    base_req.development = false;
    let base_res = build(&base_req);
    assert_eq!(base_res.verdict, Verdict::Pass, "{:?}", base_res.findings);
    let base_html = std::fs::read_to_string(base_req.out.join("index.html")).unwrap();
    assert!(!base_html.contains("<script"), "{base_html}");

    for mode in [
        "\"none\"",
        "\"on-drag\"",
        "\"interactive\"",
        "\"on-drag-with-accessory\"",
        "\"interactive-with-accessory\"",
        "mode",
    ] {
        let source = format!(
            "component App:\n  state mode = \"interactive\"\n  view:\n    column height=300:\n      scroll flex=1 keyboardDismissMode={mode}:\n        text \"Body\"\n      list listStyle=\"none\" height=120 keyboardDismissMode={mode}:\n        text \"Row\"\n"
        );
        let findings = check_source(&base_req.app.join("app.contract"), &source);
        assert!(findings.is_empty(), "{mode}: {findings:?}");

        let (_dir, mut req) = fixture(&source);
        req.development = false;
        let res = build(&req);
        assert_eq!(res.verdict, Verdict::Pass, "{mode}: {:?}", res.findings);
        let html = std::fs::read_to_string(req.out.join("index.html")).unwrap();
        assert_eq!(html, base_html, "{mode} must emit no web bytes");
        assert!(!html.contains("keyboardDismissMode"), "{mode}: {html}");
        assert!(!html.contains("keyboard-dismiss-mode"), "{mode}: {html}");
    }

    let invalid = check_source(
        &base_req.app.join("app.contract"),
        "component App:\n  view:\n    scroll flex=1 keyboardDismissMode=1:\n      text \"Body\"\n",
    );
    assert!(
        !invalid.is_empty(),
        "non-string keyboardDismissMode must be refused"
    );

    let active_base_src = r#"component App:
  state compact = false
  action toggle:
    compact = !compact
  view:
    column height=300:
      button "Toggle" press=toggle
      text (compact ? "Compact" : "Full")
      for item in [1, 2] key=item:
        scroll height=60:
          text "Row"
"#;
    let active_mode_src = active_base_src.replace(
        "scroll height=60:",
        r#"scroll height=60 keyboardDismissMode=(compact ? "on-drag" : "interactive"):"#,
    );
    let (_ab_dir, mut ab_req) = fixture(active_base_src);
    ab_req.development = false;
    let ab_res = build(&ab_req);
    assert_eq!(ab_res.verdict, Verdict::Pass, "{:?}", ab_res.findings);
    let ab_html = std::fs::read_to_string(ab_req.out.join("index.html")).unwrap();

    let (_am_dir, mut am_req) = fixture(&active_mode_src);
    am_req.development = false;
    let am_res = build(&am_req);
    assert_eq!(am_res.verdict, Verdict::Pass, "{:?}", am_res.findings);
    let am_html = std::fs::read_to_string(am_req.out.join("index.html")).unwrap();
    assert_eq!(
        am_html, ab_html,
        "dynamic keyboardDismissMode on active app must emit no web bytes"
    );

    let live_base_src = r#"component App:
  state rows = [1, 2]
  state compact = false
  action toggle:
    compact = !compact
    rows = []
  view:
    column height=300:
      button "Toggle" press=toggle
      text (compact ? "Compact" : "Full")
      scroll flex=1:
        for item in rows key=item:
          text "Entry"
      list listStyle="none" height=120:
        for item in rows key=item:
          text "Item"
"#;
    let live_mode_src = live_base_src
        .replace(
            "scroll flex=1:",
            r#"scroll flex=1 keyboardDismissMode=(compact ? "on-drag" : "interactive"):"#,
        )
        .replace(
            r#"list listStyle="none" height=120:"#,
            r#"list listStyle="none" height=120 keyboardDismissMode="interactive":"#,
        );
    let (_lb_dir, mut lb_req) = fixture(live_base_src);
    lb_req.development = false;
    let lb_res = build(&lb_req);
    assert_eq!(lb_res.verdict, Verdict::Pass, "{:?}", lb_res.findings);
    let lb_html = std::fs::read_to_string(lb_req.out.join("index.html")).unwrap();
    assert!(lb_html.contains("<script>"), "{lb_html}");

    let (_lm_dir, mut lm_req) = fixture(&live_mode_src);
    lm_req.development = false;
    let lm_res = build(&lm_req);
    assert_eq!(lm_res.verdict, Verdict::Pass, "{:?}", lm_res.findings);
    let lm_html = std::fs::read_to_string(lm_req.out.join("index.html")).unwrap();
    assert_eq!(
        lm_html, lb_html,
        "live VDOM with keyboardDismissMode must emit identical bytes"
    );
    assert!(!lm_html.contains("keyboardDismissMode"), "{lm_html}");
    assert!(!lm_html.contains("...{}"), "{lm_html}");
}

#[test]
fn route_scroll_keeps_declared_and_computed_scrollers() {
    let source = r#"component App
  state active = false
  view
    column
      box overflow="hidden" testId="clipped"
      box overflow="hidden auto" testId="auto"
      box overflow-x="scroll" testId="x"
      box overflow-x="hidden" testId="implicit"
      box overflow="hidden" scrollTop=40 testId="bound"
      box overflow-y=(active ? "auto" : "hidden") testId="live"
      list height=80 testId="list"
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = plan::Plan::new(&compiled);
    let ids: Vec<_> = route_scroll::scroll_kinds(&plan)
        .into_iter()
        .map(|i| projection::props::literal(&plan, i, exact_kernel_style::PropId::TestId).unwrap())
        .collect();
    assert_eq!(ids, ["auto", "x", "implicit", "bound", "live", "list"]);
}

#[test]
fn native_scroll_adjustments_emit_no_web_attributes_or_effects() {
    let page = |attrs: &str| {
        let source = format!("component App\n  state mode = \"automatic\"\n  view\n    scroll height=120 {attrs}\n      text \"Body\"\n");
        crate::expr_tests::build(&source).unwrap()
    };
    let plain = page("");
    let declared = page(
        r#"-exact-respects-system-minimum-layout-margins="false" -exact-layout-margins="1 2 3 4" -exact-preserves-superview-layout-margins="true" -exact-scroll-inset-adjustment=mode -exact-scroll-content-inset="12px 0" -exact-scroll-indicator-adjustment="none" -exact-scroll-horizontal-indicator-insets="1px" -exact-scroll-vertical-indicator-insets="2px" -exact-scroll-edge-effect-style="top bottom soft" -exact-scroll-edge-effect-hidden="top""#,
    );
    assert_eq!(plain, declared);
}
