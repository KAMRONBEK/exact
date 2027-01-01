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
fn a_record_type_named_action_does_not_keep_the_copies() {
    let source = page(
        false,
        "R(a=twice, b=twice, c=later, d=now, e=held.a, f=twice)",
    )
    .replace("type R", "type action = { a: number }\ntype R")
    .replace("twice=n * 2", "twice=n * 2, held=action(a=n)")
    .replace("twice: number", "twice: number, held: action");
    let (view, errors) = expand(&source);
    assert!(errors.is_empty(), "{errors:?}");
    let exprs = Node::walk(&view).flat_map(Node::exprs);
    let products = exprs
        .flat_map(Expr::walk)
        .filter(|e| matches!(e, Expr::Binary(BinOp::Mul, ..)))
        .count();
    assert_eq!(products, 1);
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

/// Written out, the two derives are past the placement budget together.
#[test]
fn a_provided_record_with_large_derives_shares_its_own_reads() {
    let rows = ", 1".repeat(2_500);
    let source = page(
        false,
        "R(a=twice, b=twice, c=twice, d=twice, e=x.length, f=y.length)",
    )
    .replace(
        "  derive later",
        &format!("  derive x = [twice{rows}]\n  derive y = [twice{rows}]\n  derive later"),
    );
    let (view, errors) = expand(&source);
    assert!(errors.is_empty(), "{errors:?}");
    let exprs = Node::walk(&view).flat_map(Node::exprs);
    let products = exprs
        .flat_map(Expr::walk)
        .filter(|e| matches!(e, Expr::Binary(BinOp::Mul, ..)))
        .count();
    // One for the record and one in each derive.
    assert!(products <= 3, "{products}");
}

#[test]
fn a_provided_text_reads_a_computed_input_once() {
    let mut source = String::from(
        "component App:\n  state s = \"a\"\n  view:\n    Stage0(t0=s + \"!\")\ncomponent Stage0(t0: string):\n",
    );
    for stage in 0..20 {
        let next = stage + 1;
        source += &format!(
            "  derive again = t{stage} + \",\"\n  provide:\n    t{next} = again + t{stage}\n  view:\n    Stage{next}()\ncomponent Stage{next}:\n  inject:\n    t{next}: string\n"
        );
    }
    source += "  view:\n    text t20\n";
    let (view, errors) = expand(&source);
    assert!(errors.is_empty(), "{errors:?}");
    let read = Node::walk(&view).flat_map(Node::exprs).next().unwrap();
    assert!(read.walk().count() <= 10 * 20, "{}", read.walk().count());
}
