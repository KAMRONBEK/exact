use super::*;

fn run(style: &str) -> exact_op::Outcome {
    let dir = Dir::fresh().unwrap();
    let source = format!(
        r##"component App:
  state name = ""
  state ink = "#123456"
  action rename(next: string):
    name = next
  view:
    column {style}:
      input type="text" aria-label="Name" value=name input=rename caret-color="#123456" testId="name"
      text "Hello" testId="hello"
"##
    );
    std::fs::write(dir.0.join("app.contract"), source).unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        "test \"opens\":\n  type \"name\" \"Ada\"\n  expect state name == \"Ada\"\n  expect text \"hello\" == \"Hello\"\n",
    )
    .unwrap();
    exact_test(&dir.0, "app.test.contract")
}

#[test]
fn a_style_only_a_host_paints_does_not_stop_the_tests() {
    for style in [
        "",
        "caret-color=ink",
        r##"text-shadow="0 1px 2px #000000""##,
        r##"outline="2px solid #000000""##,
        r#"backdrop-filter="blur(4px)""#,
        r#"font-feature-settings="'tnum'""#,
    ] {
        let outcome = run(style);
        let rows = failures(&outcome);
        assert!(rows.iter().all(|row| row.1.is_empty()), "{style}: {rows:?}");
    }
}

#[test]
fn a_style_whose_layout_is_unknown_is_named_where_it_is_written() {
    let outcome = run("order=1 grid-auto-flow=\"row\"");
    let said = outcome.result["tests"][0].to_string();
    for part in [
        "`order` (app.contract:7)",
        "`grid-auto-flow` (app.contract:7)",
        "exact test web",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
}
