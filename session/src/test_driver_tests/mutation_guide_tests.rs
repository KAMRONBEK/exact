use super::*;

/// What `contract vocab mutation` says of a reply and of a failure holds for its example.
#[test]
fn the_mutation_entrys_example_does_what_its_text_says() {
    let entries = include_str!("../../../contract/cli/src/vocab/concepts.md");
    let entry = entries.split_once("\n## mutation: ").unwrap().1;
    let example = entry.split_once("```contract\n").unwrap().1;
    let example = example.split_once("```").unwrap().0;
    let reply =
        "text (match added { case some(r) => \"held\", case none => \"\" }) testId=\"reply\"";
    let example = format!("{example}      {reply}\n");
    let dir = Dir::fresh().unwrap();
    std::fs::write(dir.0.join("app.contract"), example).unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"answer fetch "https://items.example/items" with 200 {"ok": true}
test "a reply calls then":
  tap "add"
  expect text "note" == "Saved"
test "a failure calls on failed and keeps the last reply":
  tap "add"
  fail fetch "https://items.example/items" times 1
  tap "add"
  expect text "note" == "Could not confirm."
  expect text "reply" == "held"
test "the last reply stays while a send is pending":
  tap "add"
  defer send added
  tap "add"
  clock settle
  expect disabled "add"
  expect text "reply" == "held"
"#,
    )
    .unwrap();
    let out = exact_test(&dir.0, "app.test.contract");
    assert_eq!(out.text, "3 tests, 0 failed", "{:?}", out.findings);
}
