//! A command's arguments are compared in the positions the compiler emits them.

use contract_validate::validate_plan;

#[test]
fn an_element_reveal_matches_the_lowered_command() {
    let src = r#"component Chapters:
  state offset = 0
  action moved(x: number, y: number):
    offset = y
  action toEnd:
    scrollIntoView("end")
  action toStart:
    scrollIntoView("start", block="start", behavior="smooth")
  view:
    column gap=8:
      button "Go to the end" press=toEnd
      button "Back to the start" press=toStart
      scroll height=200 scroll=moved:
        column gap=8:
          text "Chapter 1" height=120 id="start"
          text "The end" id="end"
"#;
    let plan = contract::compile(src).expect("compile");
    let file = contract_syntax::parse(src).expect("parse");
    let expanded = contract_syntax::inline::expand(&file).expect("expand");
    let report = validate_plan(&file, &expanded, &plan);
    assert!(report.mismatches().is_empty(), "{:?}", report.mismatches());
}
