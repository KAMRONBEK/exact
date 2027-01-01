fn page(column: &str) -> String {
    format!("component App:\n  view:\n    column {column}:\n      text \"Clip\"\n")
}

#[test]
fn only_a_page_with_a_request_brings_its_script() {
    let html = crate::expr_tests::build(&page("orientationlock=\"landscape\"")).unwrap();
    assert!(
        html.contains(" data-exact-orientationlock=\"landscape\""),
        "{html}"
    );
    assert!(html.contains("orientation.lock(") && !html.contains("/*covered*/"));
    let plain = crate::expr_tests::build(&page("width=100")).unwrap();
    assert!(!plain.contains("orientation"), "{plain}");
}

#[test]
fn an_embedded_module_lets_go_when_it_ends() {
    let (_dir, mut request) =
        crate::regressions_tests::fixture(&page("orientationlock=\"landscape\""));
    request.development = false;
    let built = crate::build_embed(&request, &Default::default());
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let module = std::fs::read_to_string(request.out.join("index.js")).unwrap();
    let end = "'abort',()=>{document.removeEventListener('fullscreenchange',turn);";
    assert!(module.contains(end), "{module}");
}

#[test]
fn wake_and_orientation_select_their_own_scripts() {
    let html = crate::expr_tests::build(&page("wakelock=\"screen\"")).unwrap();
    assert!(html.contains("data-exact-wakelock=\"screen\"") && html.contains("wakeLock.request("));
    assert!(!html.contains("orientation.lock(") && !html.contains("/*covered*/"));
    for other in [
        "width=100",
        "wakelock=\"none\"",
        "orientationlock=\"portrait\"",
    ] {
        let html = crate::expr_tests::build(&page(other)).unwrap();
        assert!(!html.contains("wakeLock") && !html.contains("wakelock"));
    }
}

#[test]
fn a_constant_derive_needs_no_wake_script_even_with_live_updates() {
    let source = r#"component App:
  state count = 0
  derive idle = "none"
  action add:
    count = count + 1
  view:
    column wakelock=idle:
      button "Count" press=add
      if count > 0:
        text "More"
"#;
    for development in [true, false] {
        let (dir, result) = crate::tests::build_app(
            r#"{"app":{"name":"Clip","id":"org.example.clip"}}"#,
            source,
            development,
        );
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let html = std::fs::read_to_string(dir.path().join("out/index.html")).unwrap();
        assert!(!html.contains("wakeLock.request("));
        assert!(!html.contains("data-exact-wakelock"));
    }
}
