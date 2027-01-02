//! An alert's own picture (LLP 1258.001).

const REPLACE: &str = r#"component App:
  state replaced = false
  action replace:
    replaced = true
  view:
    column:
      button "Replace" commandfor="ask" command="show-modal"
      dialog id="ask" role="alertdialog" aria-label="Replace the dictionary?":
        image "symbol:delete" alt=""
        text "The old edition is deleted."
        button "Replace" press=replace commandfor="ask" command="close"
        button "Cancel" commandfor="ask" command="close"
"#;

#[test]
fn an_alert_has_room_for_a_picture_on_apple_and_the_web() {
    let path = std::path::Path::new("app.contract");
    let named_at_run_time = REPLACE.replace("\"ask\"", "`ask-${replaced}`");
    for source in [REPLACE, &named_at_run_time] {
        let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
        for &host in contract::MODULE_TARGETS {
            let built = contract::check_plan_target(&plan, host, Some(&map), path);
            let saved = contract::check_plan_target(&plan, host, None, path);
            if matches!(host, "ios" | "macos" | "web") {
                built.unwrap();
                saved.unwrap();
                continue;
            }
            let refusal = &built.unwrap_err()[0];
            assert_eq!(refusal.span.line, 9);
            assert!(refusal.message.contains(&format!("`{host}`")));
            assert!(refusal.message.contains("Remove the `image`"));
            assert_eq!(saved.unwrap_err()[0].message, refusal.message);
        }
    }
}

#[test]
fn a_symbol_on_an_alert_button_is_no_picture_of_the_alert() {
    let path = std::path::Path::new("app.contract");
    let source = REPLACE
        .replace("        image \"symbol:delete\" alt=\"\"\n", "")
        .replace(
            "        button \"Cancel\" commandfor=\"ask\" command=\"close\"\n",
            "        button commandfor=\"ask\" command=\"close\":\n          image \"symbol:close\" alt=\"\"\n          text \"Cancel\"\n",
        );
    let (plan, _) = contract::compile_path_source_mapped(path, &source).unwrap();
    assert!(!exact_core_plan::alert_icon(&plan));
}

#[test]
fn an_alert_shows_one_picture_at_a_time() {
    let image = "        image \"symbol:delete\" alt=\"\"\n";
    let arms = "        if replaced:\n          image \"symbol:delete\" alt=\"\"\n        else:\n          image \"symbol:checkmark\" alt=\"\"\n";
    contract::compile(&REPLACE.replace(image, arms)).unwrap();
    let repeated =
        "        for name in [\"trash\"] key=name:\n          image \"symbol:delete\" alt=\"\"\n";
    let chooser = REPLACE.replace("        text \"The old edition is deleted.\"\n", "");
    let popover = REPLACE
        .replace("dialog id=\"ask\"", "column id=\"ask\" popover=\"auto\"")
        .replace("commandfor", "popovertarget")
        .replace("command=\"close\"", "popovertargetaction=\"hide\"")
        .replace(" command=\"show-modal\"", "");
    for action in ["hide", "Hide", "toggle"] {
        let source = popover.replace(image, "");
        let source = source.replace("action=\"hide\"", &format!("action=\"{action}\""));
        let hides = contract::compile(&source).is_ok();
        assert_eq!(hides, action != "toggle", "{action}");
    }
    for (source, reason) in [
        (popover, "`image` row is not text"),
        (REPLACE.replace(image, &image.repeat(2)), "one `image`"),
        (REPLACE.replace(image, repeated), "one `image`"),
        (chooser, "`image` row is not text"),
    ] {
        let error = contract::compile(&source).unwrap_err().to_string();
        assert!(error.contains(reason), "{error}");
    }
}
