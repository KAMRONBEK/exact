use crate::{BinOp, Expr, Node, SyntaxError};

/// `Mid` provides `record` in its view or to its fill, and `Reader` reads it there.
fn page(slot: bool, record: &str) -> String {
    let (call, provider, body) = if slot {
        (":\n      Reader()", "slot", "children")
    } else {
        ("", "provide", "Reader()")
    };
    format!(
        r#"type R = {{ a: number, b: number, c: number, d: number, e: number, f: number }}
type Table = {{ rows: number[] }}
fn show(r: R) -> string = `${{r.a}}`
component App:
  state n = 3
  view:
    Mid(now=performanceNow() + 0, twice=n * 2){call}
component Mid(now: number, twice: number):
  derive later = performanceNow() + 1
  {provider}:
    r = {record}
  view:
    column:
      {body}
component Reader:
  inject:
    r: R
  view:
    text show(r)
"#
    )
}

fn expand(source: &str) -> (Vec<Node>, Vec<SyntaxError>) {
    let file = crate::parse(source).unwrap_or_else(|e| panic!("{e:?}\n{source}"));
    let (expanded, errors) = crate::inline::expand_checked(&file, false);
    (expanded.root.view.to_vec(), errors)
}

#[test]
fn a_provided_record_shares_computed_inputs_but_not_clock_reads() {
    for slot in [false, true] {
        let record = "R(a=now, b=now + 0, c=later, d=later + 0, e=twice, f=twice + 0)";
        let (view, errors) = expand(&page(slot, record));
        assert!(errors.is_empty(), "{errors:?}");
        let count = |wanted: fn(&Expr) -> bool| {
            let exprs = Node::walk(&view).flat_map(Node::exprs);
            exprs.flat_map(Expr::walk).filter(|e| wanted(e)).count()
        };
        let clock = count(|e| matches!(e, Expr::Call(name, ..) if name == "performanceNow"));
        assert_eq!(clock, 4, "slot: {slot}");
        let products = count(|e| matches!(e, Expr::Binary(BinOp::Mul, ..)));
        assert_eq!(products, 1, "slot: {slot}");
    }
}

#[test]
fn a_provided_record_past_the_placement_budget_is_accepted() {
    let record = format!("Table(rows=[twice, twice{}])", ", 1".repeat(5_000));
    for slot in [false, true] {
        let source = page(slot, &record).replace(
            "r: R\n  view:\n    text show(r)",
            "r: Table\n  view:\n    text `${r.rows.length}`",
        );
        let (_, errors) = expand(&source);
        assert!(errors.is_empty(), "slot: {slot}: {:?}", errors[0]);
    }
}
