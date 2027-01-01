fn editor(mounted: &str) -> String {
    format!(
        r#"component App:
  state open = false
  action toggle:
    open = !open
  view:
    column:
      button "Edit" press=toggle
{mounted}"#
    )
}

const FIELD: &str = "      if open:\n        input aria-label=\"Name\" autofocus=true\n";

#[test]
fn only_a_page_that_can_mount_an_autofocus_element_brings_the_script() {
    let build = |mounted: &str| crate::expr_tests::build(&editor(mounted)).unwrap();
    let plain = build(FIELD);
    assert!(plain.contains("const mounts=new MutationObserver("));
    for part in ["_windowRail", "data-exact-closing"] {
        assert!(!plain.contains(part), "{part}");
    }
    for mounted in [
        "      input aria-label=\"Name\" autofocus=true\n      text `${open}`\n",
        "      if open:\n        input aria-label=\"Name\"\n",
    ] {
        assert!(!build(mounted).contains("MutationObserver"), "{mounted}");
    }
}

#[test]
fn an_embedded_module_stops_watching_when_it_ends() {
    let (_dir, mut request) = crate::regressions_tests::fixture(&editor(FIELD));
    request.development = false;
    let built = crate::build_embed(&request, &Default::default());
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let module = std::fs::read_to_string(request.out.join("index.js")).unwrap();
    let watch = module
        .find("const mounts=new MutationObserver(")
        .expect(&module);
    assert!(
        module[watch..].contains("'abort',()=>mounts.disconnect()"),
        "{module}"
    );
}
