//! A product holds a step of the evaluator exactly when a body of its plan uses it.
use super::*;

/// The calls product with the step of a function no plan calls: the check refuses it by
/// that function and by nothing else.
#[test]
#[ignore = "builds a release product; the hourly row runs it"]
fn the_calls_product_with_an_uncalled_function_is_refused() {
    let calls = PRODUCTS.iter().find(|p| p.name == "calls").unwrap();
    let compiled = plan(calls.contract);
    let map = product("seed_calls_ceil", &compiled.encode());
    let refused = call_steps::refusals("calls", &compiled, |s| step_held(&map, s));
    assert_eq!(
        refused,
        ["calls holds the step of `ceil`, which its plan does not call"]
    );
}

/// The calls product with the `filter` step, which no body of its plan uses: the check
/// refuses it by that step and by nothing else.
#[test]
#[ignore = "builds a release product; the hourly row runs it"]
fn the_calls_product_with_an_unused_callback_step_is_refused() {
    let calls = PRODUCTS.iter().find(|p| p.name == "calls").unwrap();
    let compiled = plan(calls.contract);
    let map = product("seed_calls_filter", &compiled.encode());
    let refused = call_steps::refusals("calls", &compiled, |s| step_held(&map, s));
    assert_eq!(
        refused,
        ["calls holds the step of opcode `Filter`, which its plan does not use"]
    );
}

/// The steps that the evaluator compiles only for links that name them (`plan/build/product.rs`).
const COMPILED_WHEN_USED: [&str; 4] = [
    "opcode `CallFn`",
    "opcode `CountScalars`",
    "opcode `SendKey`",
    "opcode `PendingKey`",
];

/// The calls product with the dynamic resolver, which holds every step that its evaluator
/// compiles: the check refuses it once by each of them that no body of its plan uses, so the
/// map shows the check the symbol of every such step.
#[test]
#[ignore = "builds a release product; the hourly row runs it"]
fn the_calls_product_with_every_step_is_refused_by_each_unused_one() {
    let calls = PRODUCTS.iter().find(|p| p.name == "calls").unwrap();
    let compiled = plan(calls.contract);
    let map = product("seed_calls_resolver", &compiled.encode());
    let refused = call_steps::refusals("calls", &compiled, |s| step_held(&map, s));
    let used = call_steps::used(&compiled);
    let steps = call_steps::steps();
    let unused = (steps.iter()).filter(|(runs, step)| {
        !used.contains(step) && !COMPILED_WHEN_USED.contains(&runs.as_str())
    });
    let expected: Vec<_> = unused.map(|(runs, step)| unheld(runs, step)).collect();
    assert_eq!(refused, expected);
    println!(
        "STEP seeds linked: {} of {} steps held unused, each refused",
        expected.len(),
        steps.len()
    );
}

/// The refusal of a product that holds a step no body of its plan uses.
fn unheld(runs: &str, step: &call_steps::Step) -> String {
    let verb = if step.table == "calls" { "call" } else { "use" };
    format!("calls holds the step of {runs}, which its plan does not {verb}")
}

/// The comparison of steps reads every body of the plan and the evaluator's two whole
/// tables. Generated over every step the evaluator exports: a product that holds exactly
/// the steps its plan uses is not refused; holding one more, whichever it is, it is
/// refused by that step and by nothing else; and lacking one it uses, by that one.
#[test]
fn a_step_is_held_exactly_when_a_body_of_the_plan_uses_it() {
    let calls = PRODUCTS.iter().find(|p| p.name == "calls").unwrap();
    let compiled = plan(calls.contract);
    let used = call_steps::used(&compiled);
    let functions = used.iter().filter(|step| step.table == "calls");
    assert_eq!(
        functions.map(|step| step.name).collect::<Vec<_>>(),
        [
            "atan2",
            "calendar_diff",
            "cbrt",
            "exp",
            "format_date",
            "format_decimal",
            "log",
            "pow",
            "round",
            "sin",
            "sqrt",
            "to_fixed",
            "to_string",
            "to_upper_case",
            "trim"
        ]
    );
    let refusals =
        |held: &dyn Fn(&call_steps::Step) -> bool| call_steps::refusals("calls", &compiled, held);
    assert_eq!(refusals(&|s| used.contains(s)), [""; 0]);
    let steps = call_steps::steps();
    let (mut unused, mut lacking) = (0, 0);
    for (runs, step) in &steps {
        if used.contains(step) {
            let refused = refusals(&|s| used.contains(s) && s != step);
            assert_eq!(refused.len(), 1, "{refused:?}");
            assert!(
                refused[0].starts_with(&format!("calls lacks the step of {runs}, ")),
                "{refused:?}"
            );
            lacking += 1;
        } else {
            let refused = refusals(&|s| used.contains(s) || s == step);
            assert_eq!(refused, [unheld(runs, step)]);
            unused += 1;
        }
    }
    println!(
        "STEP seeds: {} steps exported, {unused} refused held unused, {lacking} refused lacking",
        steps.len()
    );
    assert_eq!(unused + lacking, steps.len());
    assert!(unused > 0 && lacking > 0);
}

#[test]
fn the_derive_step_matches_the_fixed_product() {
    let send = PRODUCTS.iter().find(|p| p.name == "send").unwrap();
    let child = "component App:\n  state n = 1\n  view:\n    Child(n=n)\ncomponent Child(n: number):\n  derive ids = range(n)\n  view:\n    column:\n      text `${ids.length}`\n      text `${ids.length}!`\n";
    for (source, expected, other) in [
        (send.contract, "load_derive", "load_shared_derive"),
        (child, "load_shared_derive", "load_derive"),
    ] {
        let compiled = plan(source);
        let links = exact_core_link::emit(&compiled).unwrap();
        let held = |s: &call_steps::Step| links.contains(&format!("::{}::{},", s.table, s.name));
        assert!(links.contains(&format!("op::{expected},")));
        assert_eq!(call_steps::refusals("derive", &compiled, held), [""; 0]);
        let extra = call_steps::refusals("derive", &compiled, |s| held(s) || s.name == other);
        assert_eq!(extra.len(), 1);
    }
}
