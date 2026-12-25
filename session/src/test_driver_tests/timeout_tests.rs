use super::*;

/// A test reaches a limit by moving the clock (LLP 1162.002).
#[test]
fn a_request_reaches_its_limit_when_the_test_moves_the_clock() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"type Item = { title: string }
api items:
  url "https://items.example"
  timeout 20000
  source add(title: string) -> Item:
    post "/items"
    body json
component App:
  state note = ""
  mutation added as shape Item then landed
    on failed(e):
      note = `could not confirm: ${e.code}`
  action landed:
    note = "saved"
  action add:
    send added = items.add("a")
  view:
    column:
      text note testId="note"
      text (pending(added) ? "pending" : "ready") testId="state"
      button "Add" press=add testId="add"
"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"answer fetch "https://items.example/items" with 200 {"title":"a"}
test "a held reply is late once the limit has passed":
  defer send added
  tap "add"
  clock +19999
  expect text "state" == "pending"
  clock +1
  expect text "state" == "ready"
  expect text "note" == "could not confirm: timeout"
  release send added
  expect text "note" == "could not confirm: timeout"
  tap "add"
  expect text "note" == "saved"
"#,
    )
    .unwrap();
    let out = exact_test(&dir.0, "app.test.contract");
    assert_eq!(out.text, "1 tests, 0 failed", "{:?}", out.findings);
}
