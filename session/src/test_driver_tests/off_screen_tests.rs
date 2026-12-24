use super::*;

#[test]
fn a_missing_node_the_source_names_is_reported_as_off_screen() {
    let dir = Dir::fresh().unwrap();
    let source = r#"component App:
  state name = ""
  action enter:
    name = "Ada"
  view:
    column:
      button "Sign in" press=enter testId="sign-in"
      if name != "":
        text name testId="signed-in"
        button "Sign out" press=enter testId="sign-out"
"#;
    std::fs::write(dir.0.join("app.contract"), source).unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"test "too early":
  expect text "signed-in" == "Ada"
  tap "sign-out"
test "misspelt":
  expect text "signed-im" == "Ada"
"#,
    )
    .unwrap();
    let outcome = exact_test(&dir.0, "app.test.contract");
    let off_screen = "(the source has it; it is not on screen at this step)";
    let rows = failures(&outcome);
    let [tap, text] = rows[0].1.as_slice() else {
        panic!("{rows:?}")
    };
    for (message, id) in [(text, "signed-in"), (tap, "sign-out")] {
        assert!(
            message.ends_with(&format!("{id:?} {off_screen}")),
            "{message}"
        );
    }
    assert!(
        rows[1].1[0].ends_with(r#"(did you mean "signed-in"?)"#),
        "{rows:?}"
    );
}
