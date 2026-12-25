#[test]
fn a_computed_cursor_needs_no_other_paint_or_pointer_handler() {
    for view in [
        "box cursor=shape",
        r#"box cursor=(shape == "grab" ? "pointer" : "auto")"#,
        "for word in words key=word:\n        box cursor=word",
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
        // The other hosts keep their own pointer. They take the app and link nothing for it.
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
