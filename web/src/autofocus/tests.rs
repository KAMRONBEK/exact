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
        "      if open:\n        input aria-label=\"Name\" autofocus=false\n",
    ] {
        assert!(!build(mounted).contains("MutationObserver"), "{mounted}");
    }
}

#[test]
fn only_an_open_command_for_a_page_with_dialog_autofocus_needs_the_helper() {
    for mounted in [false, true] {
        let manifest = format!(
            r#"{{"app":{{"id":"dev.exact.test","name":"Test"}},"web_mounted_references":{mounted}}}"#
        );
        for (command, autofocus) in [("close", true), ("showModal", false), ("showModal", true)] {
            let source = format!(
                r#"component App:
  action act:
    {command}("panel")
  action dismiss:
    close("panel")
  view:
    column:
      button "Act" press=act
      dialog id="panel" aria-label="Panel" autofocus={autofocus}:
        button "Dismiss" press=dismiss
"#
            );
            let (dir, result) = crate::tests::build_app(&manifest, &source, false);
            assert_eq!(result.exit_code, 0, "{:?}", result.findings);
            let page = std::fs::read_to_string(dir.path().join("out/index.html")).unwrap();
            assert_eq!(
                page.contains("function showFocusedDialog("),
                command == "showModal" && autofocus,
                "{command}, mounted={mounted}, autofocus={autofocus}"
            );
        }
    }
}

#[test]
fn only_an_invoker_that_can_open_a_dialog_with_its_own_autofocus_needs_script() {
    let build = |command, target, panel, field| {
        crate::expr_tests::build(&format!(
            r#"component App:
  view:
    column:
      button "Open" commandfor="{target}" command="{command}"
      dialog id="panel" aria-label="Panel"{panel}:
        button "Close" commandfor="panel" command="close"
        input aria-label="Name"{field}
      dialog id="other" aria-label="Other":
        button "Done" commandfor="other" command="close"
"#
        ))
        .unwrap()
    };
    let focus = " autofocus=true";
    let plain = build("show-modal", "panel", "", "");
    assert_eq!(plain, build("show-modal", "panel", " autofocus=false", ""));
    for page in [
        plain,
        build("show-modal", "panel", "", focus),
        build("close", "panel", focus, ""),
        build("show-modal", "other", focus, ""),
    ] {
        assert!(!page.contains("<script"), "{page}");
    }
    assert!(build("show-modal", "panel", focus, "").contains("<script"));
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

#[test]
fn a_persistent_shell_field_needs_no_mount_coordination() {
    let source = r#"routes nav:
  home "/":
    detail "/detail"
component App:
  action show:
    nav = push(nav, "/detail")
  view:
    main navigationKey=`${top(nav).id}`:
      input aria-label="Search" autofocus=true
      button "Show" press=show
      for visit in stack(nav) key=visit.id:
        column navigationKey=`${visit.id}`:
          text visit.name
"#;
    let (_temp, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    std::fs::write(
        request.app.join("app.json"),
        r#"{"app":{"id":"dev.exact.test","name":"Test"},"web_routes":{"client_shell":true}}"#,
    )
    .unwrap();
    let site = crate::prepare(&request).unwrap();
    let script = site
        .files
        .iter()
        .find(|(name, _)| name.starts_with("assets/session."))
        .unwrap();
    let script = std::str::from_utf8(script.1).unwrap();
    assert!(script.contains("function routeArrive("));
    assert!(!script.contains("data-exact-af"));
}
