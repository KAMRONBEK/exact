//! Stage 2 lowers `&&` and `||` to the conditionals the compiler emits.

use contract_validate::validate_plan;

#[test]
fn short_circuit_operators_match_the_compiled_derives() {
    let src = r#"component App:
  state text = ""
  state amount = 0
  derive both = text != "" && amount < 0
  derive either = text == "" || amount > 0
  derive error = text != "" && amount < 0 ? "Enter an amount, like 42.50." : ""
  view:
    column:
      text(error)
      text(`${both} ${either}`)
"#;
    let plan = contract::compile(src).unwrap();
    let file = contract_syntax::parse(src).unwrap();
    let expanded = contract_syntax::expand(&file).unwrap();
    let report = validate_plan(&file, &expanded, &plan);
    report.require_all_validated().unwrap();
}
