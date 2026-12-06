//! LLP 1017 P5: `fn` in Contract, expanded inline, proven on the runner.

use crate::source::{boxed, NoData, Source};
use exact_kernel::{Kernel, PropValue};
use exact_plan::Value;
use exact_runner::Runner;
use std::path::Path;

fn corpus(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../corpus")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn a_fn_is_a_pure_expression_over_its_parameters_expanded_where_called() {
    let plan = contract::compile(&corpus("fn.contract")).unwrap();
    let plan = contract::bake(plan, boxed(NoData)).unwrap();
    let mut r = Runner::boot(
        plan,
        boxed(NoData),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(r.derive("price"), Some(&Value::str("$12")));
    assert_eq!(r.derive("label"), Some(&Value::str("yes")));
    r.act("flip", vec![]).unwrap();
    assert_eq!(r.derive("label"), Some(&Value::str("no")));
    r.act("bump", vec![]).unwrap();
    assert_eq!(r.slot("cents"), Some(&Value::Number(5000.0)));
    assert_eq!(r.derive("price"), Some(&Value::str("$50")));
    let k = r.kernel();
    let key = k.find_by_test_id("quad")[0];
    let text = k
        .node_by_key(key)
        .unwrap()
        .props
        .iter()
        .find_map(|(id, v)| match v {
            PropValue::Str(s) if id.name() == "text" => Some(s.to_string()),
            _ => None,
        });
    assert_eq!(text.as_deref(), Some("12"));
}

#[test]
fn a_fn_sees_only_its_parameters_and_is_typed_like_a_roster_call() {
    let src = "fn f(n: number): number = n + cents\ncomponent A\n  state cents = 1\n  view\n    text `${f(1)}`\n";
    let e = contract::compile(src).unwrap_err();
    assert_eq!(e.id, "type-unknown-name", "{e}");
    let src = "fn f(n: number): number = n\ncomponent A\n  view\n    text `${f(\"a\")}`\n";
    let e = contract::compile(src).unwrap_err();
    assert_eq!(e.id, "type-argument", "{e}");
    let src = "fn f(n: number): number = n\ncomponent A\n  view\n    text `${f(1, 2)}`\n";
    let e = contract::compile(src).unwrap_err();
    assert_eq!(e.id, "type-arity", "{e}");
}

#[test]
fn scoped_actions_and_action_props_keep_their_names_when_the_roster_grows() {
    // @ref LLP 1038 D3 — `open` already names actions in the shipped readers.
    let plan = contract::compile(
        r#"component App
  state selected = ""
  action open(value: string)
    selected = value
  view
    column
      button "Direct" testId="direct" press=open("direct")
      Row(open=open)
component Row
  props
    open: action
  view
    button "Prop" testId="prop" press=open("prop")
"#,
    )
    .unwrap();
    let mut r = Runner::boot(
        plan,
        boxed(NoData),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    for id in ["direct", "prop"] {
        let key = r.kernel().find_by_test_id(id)[0];
        let view = r.kernel().node_by_key(key).unwrap().id;
        r.dispatch(view, exact_runner::Event::Press).unwrap();
        assert_eq!(r.slot("selected"), Some(&Value::str(id)));
    }
}

/// An action is in its own component's scope only (LLP 1089 D1): a child's
/// call of a standard function keeps that meaning in the expanded root,
/// whose own action of the name would otherwise capture it, in a derive, an
/// action's body and the view alike.
#[test]
fn a_childs_call_is_never_the_roots_action_of_that_name() {
    let child = r#"component Child
  state m = 0
  derive r = round(2.5)
  action go
    m = round(m + 1.5)
  view
    text `${r}` testId="r"
    button press=go testId="go"
      text `${m} ${round(0.4)}` testId="m"
"#;
    let root = r#"component App
  state n = 0
  action round(by: number)
    n = n + by
  view
    column
      button press=round(1) testId="inc"
        text `${n}`
      Child()
"#;
    let plan = contract::compile(&format!("{root}{child}")).unwrap();
    let mut r = Runner::boot(
        plan,
        boxed(NoData),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let text = |r: &Runner<Source>, id: &str| {
        let key = r.kernel().find_by_test_id(id)[0];
        let node = r.kernel().node_by_key(key).unwrap();
        node.props.iter().find_map(|(id, v)| match v {
            PropValue::Str(s) if id.name() == "text" => Some(s.to_string()),
            _ => None,
        })
    };
    assert_eq!(text(&r, "r").as_deref(), Some("3"));
    for id in ["go", "go", "inc"] {
        let key = r.kernel().find_by_test_id(id)[0];
        let view = r.kernel().node_by_key(key).unwrap().id;
        r.dispatch(view, exact_runner::Event::Press).unwrap();
    }
    // round(0 + 1.5) is 2, then round(2 + 1.5) is 4.
    assert_eq!(text(&r, "m").as_deref(), Some("4 0"));
    assert_eq!(r.slot("n"), Some(&Value::Number(1.0)));
    // The root's own call still names its action.
    let own = root.replace("Child()", "text `${round(2.5)}`");
    let e = contract::compile(&format!("{own}{child}")).unwrap_err();
    assert_eq!(e.id, "type-template-part", "{e}");
}

/// A call that fails to type against an action or `fn` named like a
/// standard function says the name is the app's (the euxy port's action
/// `sortBy(key)` beside a `derive` calling the standard `sortBy`).
#[test]
fn a_refused_call_of_a_name_that_shadows_a_standard_function_says_so() {
    let shadowed = |src: &str, id: &str, line: u32, kind: &str| {
        let e = contract::compile(src).unwrap_err();
        assert_eq!(e.id, id, "{e}");
        let note = format!(
            "`sortBy` here is your {kind} at line {line}, which shadows the standard function `sortBy`"
        );
        assert!(e.message.contains(&note), "{e}");
    };
    let rows = "shape Row\n  n: number\n";
    let action = format!(
        "{rows}component App\n  state rows = [Row(n=1)]\n  state key = \"\"\n  derive sorted = sortBy(rows, r => r.n, \"desc\")\n  action sortBy(k: string)\n    key = k\n  view\n    text `${{sorted.length}}`\n"
    );
    shadowed(&action, "type-arity", 7, "action");
    let action = action.replace("sortBy(rows, r => r.n, \"desc\")", "sortBy(1)");
    shadowed(&action, "type-argument", 7, "action");
    let fun = format!(
        "{rows}fn sortBy(k: string): string = k\ncomponent App\n  state rows = [Row(n=1)]\n  view\n    text `${{sortBy(rows, r => r.n).length}}`\n"
    );
    shadowed(&fun, "type-arity", 3, "`fn`");
    // Another component's string prop of the name is no part of it.
    let other = "component Row\n  props\n    sortBy: string\n  view\n    text sortBy\n";
    shadowed(&format!("{fun}{other}"), "type-arity", 3, "`fn`");
    // A child's action, lifted into the root as `sortBy#1`, is found under its own name.
    let lifted = "component App\n  view\n    Used()\ncomponent Used\n  state n = 0\n  action sortBy(k: number)\n    n = k\n  view\n    Child(sortBy=sortBy)\ncomponent Child\n  props\n    sortBy: action\n  view\n    button \"x\" press=sortBy(\"wrong\")\n";
    shadowed(lifted, "type-argument", 6, "action");
    // With a second component declaring the name, which one it is goes unsaid.
    let twice = format!("{lifted}component AAA\n  state m = 0\n  action sortBy(k: number)\n    m = k\n  view\n    text \"a\"\n");
    let e = contract::compile(&twice).unwrap_err();
    assert_eq!(e.id, "type-argument", "{e}");
    assert!(!e.message.contains("here is your"), "{e}");
    // A name that shadows nothing says nothing more.
    let e = contract::compile(&action.replace("sortBy", "pick")).unwrap_err();
    assert!(!e.message.contains("shadows"), "{e}");
}

/// LLP 1088 D4 reads an initializer's call targets as `infer` resolves
/// them: a roster call or a file `fn` that shares a state's name is not
/// that state, and a state named like the roster call it starts from
/// compiles (Astra's batch 2 review). An action called there is still
/// refused.
#[test]
fn an_initializer_calls_the_roster_and_fns_not_states_of_that_name() {
    for src in [
        "component App\n  state length = \"abc\".length\n  view\n    text `${length}`\n",
        "fn twice(n: number): number = n * 2\ncomponent App\n  state twice = twice(2)\n  view\n    text `${twice}`\n",
        "fn twice(n: number): number = n * 2\ncomponent App\n  state n = twice(2)\n  state twice = 1\n  view\n    text `${n} ${twice}`\n",
    ] {
        if let Err(e) = contract::compile(src) {
            panic!("{src}\n{} {}", e.id, e.message);
        }
    }
    let e = contract::compile(
        "component App\n  state n = go()\n  action go\n    n = 1\n  view\n    text `${n}`\n",
    )
    .unwrap_err();
    assert_eq!(e.id, "type-initializer-scope", "{}", e.message);
}

/// An app's `fn` named like a standard function shadows the app's own
/// calls only. The calls the compiler writes for it stay the roster's:
/// `path()`'s segment encoding and a number parameter's text, the text
/// of a bound number on a range, a `progress` or an ARIA range value,
/// and the symbol-vs-raster tint guard on a dynamic `image`.
#[test]
fn a_fn_named_like_a_standard_function_never_takes_the_compilers_own_calls() {
    let plan = contract::compile(
        r##"routes nav
  home "/"
  item "/item/:id/:n"

fn encodeRouteSegment(s: string): string = "[" + s + "]"
fn toString(n: number): string = "N"
fn startsWith(s: string, p: string): string = s + ":" + p

component App
  state id = "a b"
  state v = 3
  state m = 10
  state pic = "symbol:heart"
  action toRaster
    pic = "https://example.com/a.png"
  view
    column
      text path("item", id, v) testId="path"
      text encodeRouteSegment(id) testId="own"
      text toString(v) testId="own-number"
      text startsWith("a", "b") testId="own-starts"
      progress value=v max=m testId="progress"
      text "x" role="slider" aria-valuenow=v testId="slider"
      button "Raster" press=toRaster testId="to-raster"
      image pic testId="pic" color="#0000ff" -exact-tint-color="#ff0000" alt="Pic"
"##,
    )
    .unwrap();
    let mut r = Runner::boot(
        plan,
        boxed(NoData),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let prop = |r: &Runner<Source>, id: &str, name: &str| {
        let key = r.kernel().find_by_test_id(id)[0];
        let node = r.kernel().node_by_key(key).unwrap();
        node.props.iter().find_map(|(p, v)| match v {
            PropValue::Str(s) if p.name() == name => Some(s.to_string()),
            _ => None,
        })
    };
    let tint = |r: &Runner<Source>, id: &str| {
        let key = r.kernel().find_by_test_id(id)[0];
        r.kernel().node_by_key(key).unwrap().style.tint_color
    };
    assert_eq!(prop(&r, "path", "text").as_deref(), Some("/item/a%20b/3"));
    // The app's own calls are still its own.
    assert_eq!(prop(&r, "own", "text").as_deref(), Some("[a b]"));
    assert_eq!(prop(&r, "own-number", "text").as_deref(), Some("N"));
    assert_eq!(prop(&r, "own-starts", "text").as_deref(), Some("a:b"));
    assert_eq!(prop(&r, "progress", "value").as_deref(), Some("3"));
    assert_eq!(prop(&r, "progress", "max").as_deref(), Some("10"));
    assert_eq!(
        prop(&r, "slider", "accessibilityValueNow").as_deref(),
        Some("3")
    );
    // Symbol branch answers the tint with `currentcolor` (None); raster branch keeps `#ff0000`.
    let red: exact_kernel::ColorValue = exact_kernel::Color::parse_hex("#ff0000").unwrap().into();
    assert_eq!(tint(&r, "pic"), None);
    let btn = r
        .kernel()
        .node_by_key(r.kernel().find_by_test_id("to-raster")[0])
        .unwrap()
        .id;
    r.dispatch(btn, exact_runner::Event::Press).unwrap();
    assert_eq!(tint(&r, "pic"), Some(red));
}

#[test]
fn fn_dag_expansion_is_bounded_and_refused_promptly() {
    let mut distinct = String::from("fn f0(x: number): number = x\n");
    let mut conditional = String::from("fn f0(x: number): number = x\n");
    for i in 1..=20 {
        let p = i - 1;
        distinct.push_str(&format!(
            "fn f{i}(x: number): number = f{p}(x) + f{p}(x + 1) + f{p}(x + 2)\n"
        ));
        conditional.push_str(&format!(
            "fn f{i}(x: number): number = (x > 0 ? f{p}(x) : 0) + (x > 0 ? f{p}(x) : 0) + (x > 0 ? f{p}(x) : 0)\n"
        ));
    }
    let tail = "component App\n  view\n    text `${f20(0)}`\n";
    for src in [format!("{distinct}{tail}"), format!("{conditional}{tail}")] {
        let started = std::time::Instant::now();
        let e = contract::compile(&src).unwrap_err();
        assert_eq!(e.id, "lower-fn-size", "{e}");
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }
}
