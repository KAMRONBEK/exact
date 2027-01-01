#[test]
fn only_appkit_links_a_cursor_or_font_smoothing() {
    for view in [
        "box cursor=shape",
        r#"box cursor=(shape == "grab" ? "pointer" : "auto")"#,
        "for word in words key=word:\n        box cursor=word",
        r#"box -webkit-font-smoothing="antialiased""#,
        r#"box -webkit-font-smoothing=(shape == "grab" ? "antialiased" : "auto")"#,
    ] {
        let source = format!(
            r#"component App:
  state shape = "grab"
  state words = ["text", "move"]
  view:
    column:
      {view}
"#
        );
        let plan = contract::compile(&source).unwrap();
        let appkit = exact_core_link::emit_appkit(&plan, false, false, true, false).unwrap();
        assert!(appkit.contains("paint: Some("), "{view}: {appkit}");
        // The other hosts keep their pointer and their strokes. They take the app and link nothing.
        let uikit = |p| exact_core_link::emit_uikit(p, false, false, true, false).unwrap();
        for emit in [
            uikit,
            |p| exact_core_link::emit_android(p).unwrap(),
            |p| exact_core_link::emit(p).unwrap(),
        ] {
            let links: String = emit(&plan);
            assert!(!links.contains("PaintOp"), "{view}: {links}");
            assert!(!links.contains("paint: Some("), "{view}: {links}");
        }
    }
}

#[test]
fn only_capture_links_the_down_route() {
    let marker = exact_plan::code_links::POINTER_CAPTURE;
    for (event, capture) in [("pointerdown", false), ("pointerdowncapture", true)] {
        let plan = contract::compile(&format!(
            "component App:\n  state count = 0\n  action hear:\n    count = count + 1\n  view:\n    box {event}=hear\n"
        )).unwrap();
        assert_eq!(exact_core_link::archive_code(&plan).links(marker), capture);
        for links in [
            exact_core_link::emit_android(&plan),
            exact_core_link::emit_appkit(&plan, false, false, true, false),
            exact_core_link::emit_uikit(&plan, false, false, true, false),
        ] {
            assert_eq!(links.unwrap().contains(marker), capture, "{event}");
        }
    }
}
