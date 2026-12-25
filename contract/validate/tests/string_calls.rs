//! Stage 2 knows a string wherever the compiler leaves out `ToString`.

use contract_validate::{validate_plan, BodyVerdict, PlanValidationReport};
use exact_plan::Stdlib;

fn report(src: &str) -> PlanValidationReport {
    against(src, src)
}

fn against(src: &str, compiled: &str) -> PlanValidationReport {
    let file = contract_syntax::parse(src).unwrap();
    let expanded = contract_syntax::expand(&file).unwrap();
    let plan = contract::compile(compiled).unwrap();
    validate_plan(&file, &expanded, &plan)
}

fn app(value: &str) -> String {
    format!(
        r#"component App:
  state body = "Test "
  state n = 2
  state open = true
  state words = ["a", "b"]
  state out = ""
  derive label = `${{{value}}}`
  derive copy = {value}
  derive again = `${{copy}}!`
  action keep:
    out = `${{{value}}}?`
  view:
    text `${{label}}${{again}}${{out}}`
"#
    )
}

/// A call an app can write, or `None` for one that needs a route or that the
/// compiler writes itself.
fn example(f: Stdlib) -> Option<&'static str> {
    Some(match f.name() {
        "formatTime" => r#"formatTime(n, 0, "short")"#,
        "toString" => "n.toString()",
        "encodeURIComponent" => "encodeURIComponent(body)",
        "trim" => "body.trim()",
        "join" => r#"words.join(", ")"#,
        "formatDate" => r#"formatDate(n, 0, "medium")"#,
        "formatDateRange" => r#"formatDateRange(body, body, "medium")"#,
        "formatNumber" => r#"formatNumber(n, "decimal")"#,
        "replaceAll" => r#"body.replaceAll("t", "s")"#,
        "toLowerCase" => "body.toLowerCase()",
        "toUpperCase" => "body.toUpperCase()",
        "toFixed" => "n.toFixed(2)",
        "formatDecimal" => "formatDecimal(n, 2)",
        "formatDay" => r#"formatDay(n, n, 0, "day")"#,
        "escapeHtml" => "escapeHtml(body)",
        "formatShortcut" => r#"formatShortcut("Mod+S")"#,
        "firstGraphemes" => "firstGraphemes(body, 1)",
        "searchParam" | "fragment" | "t" | "encodeRouteSegment" => return None,
        name => panic!("give `{name}`, which returns a string, an example here"),
    })
}

#[test]
fn a_template_around_a_string_matches_the_compiled_body() {
    let calls = Stdlib::ALL.iter().filter(|f| f.returns() == "string");
    let values = calls.filter_map(|&f| example(f)).chain([
        "body.slice(1)",
        "body.trim().slice(0, 2)",
        r#"(open ? body.trim() : "none")"#,
        r#"(body.trim() + "s")"#,
    ]);
    let wrong: Vec<_> = values
        .filter_map(|v| Some((v, report(&app(v)).require_all_validated().err()?)))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_parameter_of_named_strings_is_a_string() {
    let src = r#"enum Mode = "day" | "night"
component App:
  state out = ""
  action pick(mode: Mode, n: number):
    out = `${mode} ${n}`
  view:
    button "Night" press=pick("night", 2)
      text out
"#;
    report(src).require_all_validated().unwrap();
}

#[test]
fn a_body_that_drops_the_call_is_still_refused() {
    let report = against(&app("body.trim()"), &app("body"));
    assert!(
        matches!(&report.verdicts[0], BodyVerdict::Mismatch { body, .. } if body == "derive label"),
        "{report:?}"
    );
}
