//! A build without `--cfg exact_dialogs` refuses a plan that needs its windows.

#[test]
fn a_plan_that_needs_dialogs_fails_closed() {
    let dialog = r#"component App
  view
    column width="100%" height="100%"
      button commandfor="d" command="show-modal"
        text "Open"
      dialog id="d" closedby="any"
        text "Sheet"
"#;
    let route = r#"routes nav
  home "/"
    sheet "/sheet" modal detents="medium"

component App
  view
    main
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}`
          text e.name
"#;
    for source in [dialog, route] {
        let plan = contract::compile(source).unwrap();
        assert_eq!(exact_core_link::plan_uses_dialogs(&plan), source == dialog);
        let err = exact_android::Session::boot(
            &plan.encode(),
            1,
            exact_engine_api::Viewport {
                width: 390.0,
                height: 844.0,
                font: 16.0,
            },
            exact_engine_api::SafeAreaInsets::default(),
            exact_android::FixedMeasure,
        )
        .err()
        .expect("a plan with dialogs or route sheets must fail closed without --cfg exact_dialogs (P13)");
        assert!(err.contains("exact_dialogs"), "{err}");
    }
}
