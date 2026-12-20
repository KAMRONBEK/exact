//! Stage 2 fills a call's omitted optional arguments the way the compiler does.

use contract_validate::validate_plan;

#[test]
fn a_call_that_omits_an_optional_argument_matches_the_compiled_action() {
    let src = r#"component App:
  state count = 0
  state history: number[32] = []
  action add(n: number):
    let next = count + n
    count = next
    history = history.concat([next]).slice(-31)
  view:
    column(gap=8):
      text(`${count}`)
      button("Add one", press=add(1))
"#;
    let plan = contract::compile(src).unwrap();
    let file = contract_syntax::parse(src).unwrap();
    let expanded = contract_syntax::expand(&file).unwrap();
    let report = validate_plan(&file, &expanded, &plan);
    report.require_all_validated().unwrap();
}
