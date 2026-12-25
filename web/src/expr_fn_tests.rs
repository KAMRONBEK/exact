use crate::expr_tests::{build, engine, pages};

/// A `fn` whose body maps a list, called with the caller's map index: the
/// body's callback must not take the name the caller's index has.
#[test]
fn a_fn_with_a_map_called_in_a_map_keeps_the_callers_index() {
    let source = r#"fn row(i: number) -> string = range(2).map(c => `${c * 10 + 10 + i}`).join(",")
component App:
  state n = 2
  derive grid = range(n).map((r, i) => row(i)).join("|")
  view:
    text grid testId="grid"
"#;
    let ids = ["grid".to_owned()];
    let [shown] = pages(&[build(source).unwrap()], &ids).try_into().unwrap();
    assert_eq!(shown["grid"], "10,20|11,21");
    assert_eq!(engine(source, &ids), shown);
}

#[test]
fn shared_arithmetic_in_scalar_labels_and_actions() {
    let source = r#"fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
component App:
  state n = 1
  action more:
    n = score(n, 3)
  view:
    column:
      text `${n} ${score(n, 5)} ${score(n, 6)} ${score(n, 7)}` testId="score"
      button "More" press=more
"#;
    assert_eq!(contract::compile(source).unwrap().functions.len(), 1);
    let html = build(source).unwrap();
    let ids = ["score".to_owned()];
    let labels = engine(source, &ids);
    assert_eq!(labels["score"], "1 115 132 149");
    assert!(html.contains(&labels["score"]), "{html}");
    assert!(html.contains("(s0*31)"), "a simple read needs no wrapper");
}

#[test]
fn arithmetic_in_a_callback_binds_the_computed_argument_once() {
    let source = r#"fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
component App:
  state n = 2
  derive label = range(n).map(i => score(i + 1, 5) + score(i, 3) - score(i, 2)).join("|")
  view:
    text label testId="label"
"#;
    let plan = contract::compile(source).unwrap();
    assert_eq!(plan.functions.len(), 1);
    let js = super::expr(&crate::plan::Plan::new(&plan), plan.derives[0].body).unwrap();
    assert_eq!(js.matches("+1)").count(), 1, "{js}");
    let ids = ["label".to_owned()];
    let [shown] = pages(&[build(source).unwrap()], &ids).try_into().unwrap();
    assert_eq!(shown["label"], "132|162", "{shown:?}");
    assert_eq!(engine(source, &ids), shown);
}

#[test]
fn shared_calls_in_a_live_derive_keep_nested_arguments_in_scope() {
    let source = r#"fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
component App:
  state n = 2
  derive label = `${score(score(n + 1, 2), n + 3)} ${score(n + 1, score(n + 2, n + 1))}`
  action more:
    n = n + 1
  view:
    column:
      text label
      button "More" press=more
"#;
    let plan = contract::compile(source).unwrap();
    assert_eq!(plan.functions.len(), 1);
    let js = super::expr(&crate::plan::Plan::new(&plan), plan.derives[0].body).unwrap();
    let run = crate::tests::bun::run(&format!("const s0=2; console.log({js})"));
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(run.stdout, b"3924 2997\n");
}

#[test]
fn shared_arithmetic_initializes_live_state_and_folds_fixed_styles() {
    let source = r#"fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
fn step(x: number) -> number = x < 100 ? 200 : 400
component App:
  state n = score(1, 2)
  state base = 1
  derive size = score(base, 2)
  action more:
    n = step(n)
  view:
    column:
      text `${n} ${score(n, 5)}` width=size
      button "More" press=more
"#;
    let plan = contract::compile(source).unwrap();
    assert_eq!(plan.functions.len(), 1);
    let web = crate::plan::Plan::new(&plan);
    assert_eq!(
        crate::bindings::evaluate(&web, plan.derives[0].body),
        Some(exact_plan::Value::Number(64.))
    );
    for app in [source, &source.replace("column:", "column padding-top=n:")] {
        let page = build(app).unwrap();
        assert!(page.contains("64 2068"), "{page}");
    }
}

#[test]
fn shared_calls_keep_turn_order_and_checked_numeric_segments() {
    let source = r#"routes nav
  home "/"
    item "/items/:id"
  notfound
type Row = { n: number }
fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
component App
  state n = 1e21
  state row = Row(n=1)
  state out = 0
  action more
    let next = score(n, 3)
    n = 0
    out = next
  action openNum
    nav = push(nav, path("item", `${score(n, 1)}`))
  action openRow
    nav = push(nav, path("item", `${score(row.n, 1)}`))
  view
    column
      text `${out}`
      button "More" press=more
      button "Number" press=openNum
      button "Field" press=openRow
"#;
    let plan = contract::compile(source).unwrap();
    assert_eq!(plan.functions.len(), 1);
    let web = crate::plan::Plan::new(&plan);
    let mut scope = super::Scope::default();
    scope.turns = true;
    let js = |i: usize| super::lower(&web, plan.actions[i].body, &scope).unwrap();
    let (write, num, field) = (js(0), js(1), js(2));
    assert!(
        write.find('%').unwrap() < write.find("write(").unwrap(),
        "{write}"
    );
    assert!(
        num.contains(".replace('+','%2B')") && !num.contains("urlEncode("),
        "{num}"
    );
    assert!(field.contains("urlEncode("), "{field}");
}

#[test]
fn selection_count_indexes_the_selection_in_plain_and_metered_scripts() {
    let src = r#"component App:
  state visible: number[256] = []
  state selected: number[256] = []
  derive count = visible.filter(id => selected.includes(id)).length
  view:
    text count.toString()
"#;
    let raw = contract::compile(src).unwrap();
    let plan = crate::plan::Plan::new(&raw);
    let code = raw.derives[0].body;
    let plain = super::expr(&plan, code).unwrap();
    let metered = super::lower(
        &plan,
        code,
        &super::Scope {
            page: true,
            ..Default::default()
        },
    )
    .unwrap();
    let run = crate::tests::bun::run(&format!(
        r#"
const s0 = Array.from({{length:256}}, (_,i)=>i), s1 = s0.map(i=>i+256);
let pageSteps = 512, kept = 0;
function pageSize() {{ kept++; }}
function count() {{ return {metered} }}
if (count() !== 0) throw Error('disjoint pages');
pageSteps--;
try {{ count(); throw Error('undercharged'); }}
catch(e) {{ if(e.message !== 'IterationLimit') throw e; }}
s0.splice(0,256,NaN,-0,2,2,8);
s1.splice(0,256,2,NaN,2,0);
s1.includes = () => {{ throw Error('rescanned'); }};
if ({plain} !== 4 || count() !== 4 || kept !== 4) throw Error('membership');
"#
    ));
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn selection_count_shares_a_length_with_another_branch() {
    let source = r#"component App:
  state visible = ["a", "b", "b"]
  state selected = ["b", "b"]
  state all = false
  derive count = (all ? visible : visible.filter(id => selected.includes(id))).length
  view:
    text count.toString()
"#;
    let raw = contract::compile(source).unwrap();
    let js = super::expr(&crate::plan::Plan::new(&raw), raw.derives[0].body).unwrap();
    let run = crate::tests::bun::run(&format!(
        "const s0=['a','b','b'],s1=['b','b'],read=s2=>{js};console.log(read(false),read(true))"
    ));
    assert_eq!(run.stdout, b"2 3\n", "{js}");
}
