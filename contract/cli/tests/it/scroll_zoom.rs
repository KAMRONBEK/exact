//! Hosts whose `scroll` zooms its child, and the refusal on the others.

#[test]
fn hosts_without_a_zoom_refuse_it_and_say_what_works() {
    let source = "component App:\n  view:\n    scroll height=200 -exact-max-zoom=4:\n      column width=\"100%\" height=\"100%\"\n";
    let path = std::path::Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source);
    for &host in contract::MODULE_TARGETS {
        let built = contract::check_plan_target(&plan, host, Some(&map), path);
        let saved = contract::check_plan_target(&plan, host, None, path);
        let checked = session.check_target(path, Some(host), &mut Default::default());
        if matches!(host, "web" | "android" | "ios" | "macos") {
            built.unwrap();
            saved.unwrap();
            checked.unwrap();
            continue;
        }
        let refusal = &checked.err().unwrap()[0];
        assert_eq!(refusal.span.line, 3);
        for part in [
            &*format!("`{host}` does not zoom a `scroll` yet"),
            "Remove `-exact-max-zoom`",
            "increase the photo’s `width` and `height`",
        ] {
            assert!(refusal.message.contains(part), "{refusal}");
        }
        assert_eq!(saved.unwrap_err()[0].message, refusal.message);
        assert_eq!(built.unwrap_err()[0].message, refusal.message);
    }
}

#[test]
fn zoom_state_requires_a_zooming_scroll_and_a_host_that_restores_it() {
    let source = r#"component App:
  state scale = 1
  state x = 0.5
  state y = 0.5
  action save(z: number, cx: number, cy: number):
    scale = z
    x = cx
    y = cy
  view:
    scroll height=200 -exact-max-zoom=4 -exact-initial-zoom=scale -exact-zoom-center-x=x -exact-zoom-center-y=y zoomend=save:
      column width="100%" height="100%"
"#;
    let path = std::path::Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source);
    for &host in contract::MODULE_TARGETS {
        for checked in [
            contract::check_plan_target(&plan, host, Some(&map), path),
            contract::check_plan_target(&plan, host, None, path),
            session
                .check_target(path, Some(host), &mut Default::default())
                .map(|_| ()),
        ] {
            if matches!(host, "ios" | "android") {
                checked.unwrap();
            } else {
                let error = &checked.unwrap_err()[0];
                assert!(
                    error.message.contains(host) && error.message.contains("zoomend"),
                    "{error}"
                );
            }
        }
    }
    assert!(contract::compile(&source.replace("-exact-max-zoom=4", "")).is_err());
    for value in [
        "2",
        "(scale > 1 ? 2 : 0.5)",
        "(scale > 1 ? 0.5 : -1)",
        r#"(scale > 1 ? 0.5 : "bad")"#,
    ] {
        assert!(
            contract::compile(&source.replace("center-x=x", &format!("center-x={value}"))).is_err(),
            "{value}"
        );
    }
    assert!(contract::compile(&source.replace("cx: number", "cx: string")).is_err());
}
