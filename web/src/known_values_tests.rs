use super::*;
use crate::bindings::ConstantScope;
use crate::expr_tests::build;
use exact_core_eval::run;

fn settled(source: &str) -> (Plan, Plan) {
    let plan = contract::compile(source).unwrap_or_else(|error| panic!("{error:?}\n{source}"));
    let after = settle(plan.clone(), &Default::default()).unwrap().plan;
    (plan, after)
}

/// As a publication settles `source`, with the notes of its calls.
fn noted(source: &str) -> (Plan, Plan, contract_lower::Expansions) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    std::fs::write(&path, source).unwrap();
    let mut census = crate::census::Census::default();
    let (compiled, _) = crate::compile_publication_warned(&path, &mut census, None).unwrap();
    let (plan, map) = compiled;
    let after = settle(plan.clone(), map.expansions()).unwrap();
    (plan, after.plan, after.notes)
}

/// A use decides what its known arguments decide, wherever the component reads them.
#[test]
fn known_arguments_publish_like_their_values_written_out() {
    let page = |live: bool, width: &str, text: &str| {
        let (state, press) = if live {
            (
                "  state count = 0\n  action more:\n    count = count + 1\n",
                "      button `${count}` press=more\n",
            )
        } else {
            ("", "")
        };
        let source = format!(
            r#"fn pad(size: string) -> number = size == "tiny" ? 2 : size == "base" ? 8 : 12
fn twice(n: number) -> number = pad("base") + n * 2
component App:
{state}  view:
    column:
{press}      Pill(size="tiny", on=true, n=3, note=some("a"), gone=none)
component Pill(size: string, on: bool, n: number, note: string?, gone: string?):
  derive small = size == "tiny" || size == "small"
  view:
    column width={width}:
      text {text}
"#
        );
        build(&source).unwrap_or_else(|error| panic!("{error}\n{source}"))
    };
    for live in [false, true] {
        for (width, value) in [
            (r#"(size == "tiny" ? 10 : 20)"#, "10"),
            (r#"(size != "tiny" ? 10 : 20)"#, "20"),
            ("pad(size)", "2"),
            ("twice(n)", "14"),
            ("(small ? pad(size) : n)", "2"),
            ("(!on ? 10 : n > 2 && small ? 30 : 40)", "30"),
        ] {
            assert_eq!(
                page(live, width, "\"t\""),
                page(live, value, "\"t\""),
                "{width}"
            );
        }
        for (text, value) in [
            ("`${size}-${n}`", "\"tiny-3\""),
            ("(size + \"!\")", "\"tiny!\""),
            (
                "(match note { case some(v) => v, case none => size })",
                "\"a\"",
            ),
            (
                "(match gone { case some(v) => v, case none => size })",
                "\"tiny\"",
            ),
            ("(note ?? size)", "\"a\""),
        ] {
            assert_eq!(page(live, "1", text), page(live, "1", value), "{text}");
        }
    }
}

/// The page of an app that sends data compares through a call, and its components' values are
/// cached. Neither is left for values that the build knows.
#[test]
fn a_page_with_a_mutation_keeps_only_what_its_state_decides() {
    let source = r#"type Note = { id: string }
source rename(id: string) -> Note:
  url "https://fixture.example/{id}"
  method "PATCH"
  body json
component App:
  state picked = ""
  mutation saved as shape Note
  action pick(label: string):
    picked = label
    send saved = rename(label)
  view:
    column:
      Pill(label="W", size="tiny", count=1, picked=picked, press=pick)
component Pill(label: string, size: string, count: number, picked: string, press: action(string)):
  state open = false
  derive small = size == "tiny" || size == "small"
  action flip:
    open = !open
  view:
    column gap=(small ? 2 : 6) background-color=(picked == label ? "yellow" : "white"):
      button "Pick" press=press(label)
      button "Flip" press=flip
      Dot(size=(small ? "small" : "base"), open=open)
      if count > 5:
        text "never"
      if open && small:
        text "open"
component Dot(size: string, open: bool):
  derive side = size == "small" ? 6 : 10
  view:
    column width=side height=(open ? side : 1)
"#;
    let html = build(source).unwrap();
    let script = html.split_once("<script").unwrap().1;
    for absent in [
        "equal(\"",
        "\"tiny\"",
        "\"small\"",
        "derived(",
        "never",
        "10px",
        "?true:",
    ] {
        assert!(!script.contains(absent), "{absent}: {script}");
    }
    for call in script.split("kept(").skip(1) {
        assert!(!call.starts_with(|c: char| c.is_ascii_digit()), "{script}");
    }
    assert_eq!(script.matches("s0===\"W\"").count(), 1, "{script}");
}

/// Reading through a derived value or leaving out a side never changes what an expression gives.
#[test]
fn each_settled_expression_gives_the_value_of_the_one_it_replaces() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut changed = 0;
    let mut paths = Vec::new();
    for app in std::fs::read_dir(root.join("apps/web-fixture")).unwrap() {
        paths.push(app.unwrap().path().join("app.contract"));
    }
    paths.extend(
        ["shop", "notes", "studio"].map(|app| root.join(format!("apps/{app}/app.contract"))),
    );
    for path in paths.iter().filter(|path| path.exists()) {
        let Ok(plan) = contract::compile_path(path) else {
            continue;
        };
        let after = settle(plan.clone(), &Default::default()).unwrap().plan;
        changed += compare(&plan, &after, &path.display().to_string());
    }
    let source = r#"fn pick(a: string, b: string, n: number) -> string =
  a == "x" ? (n > 1 ? `${b}${n}` : b) : a == b ? "same" : b
fn mix(k: string, m: string, o: number) -> string =
  pick(k, m + k, o) + (o > 2 ? pick(m, k, o) : m)
component App:
  state s = "x"
  state n = 2
  state list = ["a", "b"]
  derive known = "x"
  derive alias = s
  derive again = alias
  view:
    column:
      text pick(known, s, n)
      text pick(s, known, 3)
      text pick(again, "q", n)
      text pick("y", again, 1)
      text pick("x", pick("x", s, 3), n)
      text list.map(item => pick("x", item, 4) + pick(item, known, 0)).join(",")
      text mix(known, s, n)
      text mix(s, known, n)
      text mix(s, "z", 3)
      text (s == "x" && known == "x" ? "both" : "one")
      text (known == "y" || s == "x" ? "either" : "none")
      text `${1 / 4}${-n}${known.length}`
"#;
    let (plan, after) = settled(source);
    changed += compare(&plan, &after, source);
    assert!(changed > 10, "{changed}");
}

#[test]
fn choices_above_earlier_operands_still_fold_the_known_value() {
    for (n, list) in [(1, r#"["a", "b"]"#), (0, "[]")] {
        let source = format!(
            r#"component App:
  state s = "x"
  state n = {n}
  state list: string[] = {list}
  derive known = "x"
  view:
    text [known, s, n > 0 ? "first" : "last", match list.at(n) {{ case some(v) => v, case none => known }}].join(",")
"#
        );
        let (plan, after) = settled(&source);
        assert_eq!(compare(&plan, &after, &source), 1, "{source}");
    }
}

/// The number of expressions that changed and that both plans could evaluate from their first state.
fn compare(before: &Plan, after: &Plan, name: &str) -> usize {
    let value = |plan: &Plan, code: Code| {
        let slots: Vec<_> = (plan.slots.iter())
            .map(|slot| crate::bindings::evaluate(&crate::plan::Plan::new(plan), slot.init))
            .map(|value| value.unwrap_or(Value::Unit))
            .collect();
        let mut scope = ConstantScope {
            plan: Some(plan),
            slots: &slots,
            lazy_derives: Some((0, BTreeMap::new())),
            ..Default::default()
        };
        run(&lower(plan.code(code)).unwrap(), plan, &mut scope).ok()
    };
    // Decided conditions add their values after the plan's own.
    let bindings = before.bindings.iter().map(|row| row.expr);
    let bindings = bindings.zip(after.bindings.iter().map(|row| row.expr));
    let derives = before.derives.iter().map(|row| row.body);
    let derives = derives.zip(after.derives.iter().map(|row| row.body));
    let mut changed = 0;
    for (old, new) in bindings.chain(derives) {
        if before.code(old) == after.code(new) {
            continue;
        }
        if let Some(expected) = value(before, old) {
            assert_eq!(Some(expected), value(after, new), "{name}");
            changed += 1;
        }
    }
    changed
}

/// A read that would refuse stays where the page reads it.
#[test]
fn a_known_value_that_refuses_stays_in_the_page() {
    let (_, after) = settled(
        "component App:\n  view:\n    column:\n      Half(n=0)\ncomponent Half(n: number):\n  view:\n    text `${1 / n}`\n",
    );
    let divides = after.bindings.iter().any(|row| {
        instructions(after.code(row.expr)).any(|i| i.is_ok_and(|i| i.op == Opcode::Div))
    });
    assert!(divides);
}

/// A noted call that still stands in the page covers exactly its body, also beside a side that was
/// left out, and a call whose arguments are held back gives the same value.
#[test]
fn each_call_that_stays_is_noted_where_its_body_stands() {
    let mut uses = String::new();
    for a in ["\"k\"", "s"] {
        for b in ["\"long\"", "s", "inner(s, \"q\")", "[\"b\"].join(\",\")"] {
            for n in ["0", "3", "n"] {
                uses +=
                    &format!("      text mid({a}, {b}, {n}) + outer(mid({a}, {b}, n), {b}, {n})\n");
            }
        }
    }
    let source = format!(
        r#"fn inner(a: string, b: string) -> string = b.length > 2 ? `${{a}}-${{b}}` : `${{b}}${{a}}`
fn mid(a: string, b: string, n: number) -> string = n > 1 ? b : inner(b, a)
fn outer(a: string, b: string, n: number) -> string =
  n > 2 ? mid(a, b, n) + inner(a, b) : (n > 0 ? mid(b, a, n) : inner(a, b)) + a
component App:
  state s = "xyz"
  state n = 2
  view:
    column:
{uses}"#
    );
    let (plan, after, notes) = noted(&source);
    assert!(compare(&plan, &after, &source) > 20);
    let mut count = 0;
    for code in expressions(&after) {
        let code = after.code(code);
        for note in notes.get(code).into_iter().flatten() {
            let mut open = 0;
            let mut at = BTreeMap::new();
            for i in instructions(code).map(Result::unwrap) {
                at.insert(i.pc, open);
                open += i32::from(i.op == Opcode::BindLocal) - i32::from(i.op == Opcode::DropLocal);
            }
            let places = [note.start, note.end].map(|pc| at[&(pc as usize)]);
            assert_eq!(places, [i32::from(note.locals); 2], "{note:?}");
            count += 1;
        }
    }
    assert!(count > 20, "{count}");
}

/// What the page leaves out for a value that only the release answers is still checked.
#[test]
fn an_arm_that_a_delivery_answer_excludes_is_still_checked() {
    let error = build(
        r#"type Delivery = { production: bool }
component App:
  state n = 0
  resource installed = exactDelivery() as shape Delivery
  action more:
    n = n + 1
  view:
    column:
      button `${n}` press=more
      if pending(installed) && n > 1:
        text "arm" aria-labelledby="missing"
"#,
    )
    .unwrap_err();
    assert!(error.contains("\"missing\""), "{error}");
}

/// A decided condition prints its taken side alone, in the pages of each route and in one that
/// draws its stack.
#[test]
fn a_routed_page_prints_only_the_taken_side() {
    let page = |stack: bool, test: &str| {
        let (root, rows) = if stack {
            (
                "main navigationKey=`${top(nav).id}` navigate=follow",
                "      for entry in stack(nav) key=entry.id:\n  ",
            )
        } else {
            ("column", "")
        };
        let (_dir, mut request) = crate::regressions_tests::fixture(&format!(
            r#"routes nav:
  home "/" render=build
  about "/about" render=build
component App:
  state n = 0
  action more:
    n = n + 1
  action follow(url: string):
    nav = go(nav, url)
  view:
    {root}:
      button `${{n}}` press=more
      button "Go" press=follow("/about")
{rows}      Pill(size="tiny", n=n)
component Pill(size: string, n: number):
  view:
    column:
      if {test}:
        text `yes ${{n}}`
      else:
        text "no"
"#
        ));
        request.development = false;
        let files = crate::prepare(&request).unwrap().files;
        let scripts =
            (files.iter()).filter(|(name, _)| name.ends_with(".html") || name.ends_with(".js"));
        scripts
            .map(|(_, bytes)| std::str::from_utf8(bytes).unwrap())
            .collect::<String>()
    };
    for stack in [false, true] {
        for (test, kept, left) in [
            ("size == \"tiny\" || n > 1", "(\"yes \"", "\"no\""),
            ("size == \"base\"", "\"no\"", "\"yes \""),
        ] {
            let script = page(stack, test);
            assert!(script.contains(kept), "{script}");
            for absent in [left, "(true?", "(false?", "{return []}"] {
                assert!(!script.contains(absent), "{absent}: {script}");
            }
        }
    }
}

/// A page chain's identity follows its expressions when the values that they read are worked out.
#[test]
fn a_page_chain_builds_beside_a_decided_condition() {
    let page = |size: &str, query: &str, gate: &str| {
        build(&format!(
            r#"type Page = {{ items: string[4], next: string? }}
source posts(after: string, size: string) -> Page:
  url "https://api.example.com/posts?after={{after}}&size={{size}}"
component App:
  state term = "new"
  derive size = "ten"
  derive query = term + "!"
  derive again = query
  resource feed = posts(cursor ?? {query}, {size})
    pages cursor: string
    next page => page.next
    limit 3
    when {gate}
  action advance:
    more feed
    term = "old"
  view:
    column:
      text feed.length.toString()
      button "More" press=advance
      if size == "ten":
        text term
"#
        ))
        .unwrap()
    };
    let written = page("\"ten\"", "query", "query != \"\"");
    assert_eq!(
        page("size", "again", "size == \"ten\" && query != \"\""),
        written
    );
}

/// `exact check` and a build refuse a state in a kept condition alike, also when the build then
/// leaves the condition out.
#[test]
fn a_refusal_in_a_condition_that_the_compiler_kept_stands() {
    for test in ["true", "false"] {
        let error = build(&format!(
            r#"type Row = {{ id: string }}
source rows() -> Row[]:
  url "https://api.example.com/rows"
component App:
  resource list = rows()
  view:
    column:
      text list.length.toString()
      svg viewBox="0 0 24 24":
        if {test}:
          Dot(name=list.length.toString())
component Dot(name: string):
  state ink = name
  view:
    circle r=8 fill=ink
"#
        ))
        .unwrap_err();
        assert!(error.contains("finite constant alternatives"), "{error}");
    }
}

/// Only what is left out, or a value that takes an expression's place, needs a check of the whole
/// plan. Reading through a name and working out a part of an expression do not.
#[test]
fn a_plan_that_keeps_every_side_is_not_checked_twice() {
    for (text, checked) in [
        ("again", false),
        ("`${1 + 1} ${again}`", false),
        ("(1 + 1 == 2 ? again : s)", true),
        ("known", true),
        ("(flag ? 1 : 1).toString()", true),
        ("(flag ? 0 : -0).toString()", false),
        (r#"`${s} ${flag ? "x" : "x"}`"#, true),
        (r#"(flag ? "x" : "x")"#, true),
        (r#"(flag ? "x" : "y")"#, false),
        (r#"(1 / n > 0 ? "x" : "x")"#, false),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state s = \"x\"\n  state flag = true\n  state n = 0\n  derive known = \"k\"\n  derive first = s + \"!\"\n  derive again = first\n  view:\n    column:\n      text {text}\n"
        ))
        .unwrap();
        assert_eq!(decides(&plan), checked, "{text}");
        assert!(settle(plan.clone(), &Default::default()).is_ok());
    }
}

/// An app whose rows compile once, with `variants` as their fixed argument.
fn rows(variants: [&str; 3], test: &str) -> String {
    let uses: String = (variants.iter().enumerate())
        .map(|(i, variant)| format!("      Row(label=\"{i}\", variant={variant})\n"))
        .collect();
    format!(
        r#"component App:
  state kind = "loud"
  action calm:
    kind = "calm"
  view:
    column:
      button "Calm" press=calm
{uses}component Row(label: string, variant: string):
  state n = 1
  action more:
    if {test}:
      n = n + 10
    else:
      n = n * 3
  view:
    column:
      button "More" press=more
      text `${{label}} ${{{test} ? "loud" : "calm"}} ${{n}}`
"#
    )
}

/// The three rows' texts at the start and after each of two presses of every button.
fn presses(html: &str) -> String {
    use crate::component_factories::component_dom::{extract_scripts, run};
    let printed = run(
        &extract_scripts(html),
        r#"
const shown = () => walk(root).filter(text => !['More', 'Calm'].includes(text)).join();
const seen = [shown()];
const press = name => buttons(root).filter(b => walk(b)[0] === name).forEach(b => b.onclick(ev()));
for (let turn = 0; turn < 2; turn++) {
  press('More');
  press('Calm');
  seen.push(shown());
}
console.log(seen.join('/'));"#,
    );
    printed.lines().next().unwrap().to_owned()
}

/// A component compiled once decides, in its view and its actions, what the arguments of all its
/// uses decide alike. It keeps what they decide differently or what its state decides.
#[test]
fn a_component_compiled_once_decides_what_all_its_uses_decide() {
    const LOUD: &str = "\"loud\"";
    const MID: &str = "\"mid\"";
    const LOW: &str = "\"low\"";
    let loud =
        "0 loud 1,1 loud 1,2 loud 1/0 loud 11,1 loud 11,2 loud 11/0 loud 21,1 loud 21,2 loud 21";
    let calm = "0 calm 1,1 calm 1,2 calm 1/0 calm 3,1 calm 3,2 calm 3/0 calm 9,1 calm 9,2 calm 9";
    let mixed =
        "0 loud 1,1 calm 1,2 calm 1/0 loud 11,1 calm 3,2 calm 3/0 loud 21,1 calm 9,2 calm 9";
    let state =
        "0 loud 1,1 loud 1,2 loud 1/0 loud 11,1 loud 11,2 calm 11/0 loud 21,1 loud 21,2 calm 33";
    let live =
        "0 calm 1,1 calm 1,2 calm 1/0 loud 3,1 loud 3,2 loud 3/0 loud 13,1 loud 13,2 loud 13";
    for (variants, test, compares, expected) in [
        ([LOUD; 3], "variant == \"loud\"", false, loud),
        ([LOW, MID, LOW], "variant == \"loud\"", false, calm),
        ([LOUD, MID, LOW], "variant == \"loud\"", true, mixed),
        ([LOUD, LOUD, "kind"], "variant == \"loud\"", true, state),
        ([LOUD; 3], "(variant == \"loud\" && n > 2)", false, live),
    ] {
        let html = build(&rows(variants, test)).unwrap();
        assert!(html.contains("function _c0("), "{html}");
        let script = html.split_once("<script").unwrap().1;
        let compared = script.contains("===\"loud\"") || script.contains("equal(");
        assert_eq!(compared, compares, "{variants:?} {test}: {script}");
        assert_eq!(presses(&html), expected, "{variants:?} {test}");
    }
}

/// A call that ends one side of a live choice, or the body of a callback, becomes its value.
#[test]
fn a_known_call_at_the_end_of_a_live_side_becomes_its_value() {
    let source = r#"fn tone(name: string) -> string = `${name} by it`
fn share(n: number) -> string = `${1 / n} of it`
fn each(s: string, name: string) -> string =
  (name == "loud" ? "!" : "?") + [s, "z"].map(x => tone(name)).join(",")
fn wrap(s: string, name: string) -> string =
  (name == "loud" ? "!" : "?") + (s == "x" ? s : tone(name))
component App:
  state s = "x"
  view:
    column:
      text (s == "x" ? tone("quiet") : s)
      text (s == "x" ? s : tone("loud"))
      text (s == "x" ? "a" : s == "y" ? "b" : tone("quiet"))
      text each(s, "loud")
      text wrap(s, "quiet") + wrap(s, "loud")
      text (s == "x" ? s : share(0))
"#;
    let (plan, after, _) = noted(source);
    assert_eq!(compare(&plan, &after, source), 5);
    let code: Vec<_> = (after.bindings.iter())
        .flat_map(|row| instructions(after.code(row.expr)).map(Result::unwrap))
        .collect();
    let count = |op| code.iter().filter(|i| i.op == op).count();
    let left = [Opcode::Eq, Opcode::Concat, Opcode::Div].map(count);
    // `tone` has left its `Concat`s in none of the calls. The one that would refuse stays.
    assert_eq!(left, [7, 5, 1]);
}

/// A decided choice can end a live side where the call around both ends. That call stays noted.
#[test]
fn a_call_stays_noted_when_a_decided_choice_ends_with_it() {
    for body in [
        r#"s == "x" ? s : (flag ? "a" : "b")"#,
        r#"[s, "z"].map(x => flag ? "a" : "b").join(s)"#,
        r#"s + [s].map(x => x == "x" ? x : (flag ? "a" : "b")).join("")"#,
    ] {
        let source = format!(
            r#"fn wrap(s: string, flag: bool) -> string = {body}
component App:
  state s = "x"
  view:
    column:
      text wrap(s, false)
"#
        );
        let (plan, after, notes) = noted(&source);
        assert_eq!(compare(&plan, &after, &source), 1);
        let code = expressions(&after).into_iter().map(|code| after.code(code));
        let kept: usize = code.filter_map(|code| notes.get(code)).map(Vec::len).sum();
        assert_eq!(kept, 1, "{body}");
    }
}

/// A refusal and the values of a state are found in the source by the place of a statement.
#[test]
fn each_statement_of_a_rewritten_action_keeps_its_first_place() {
    let plan = contract::compile(
        r#"component App:
  state n = 0
  state s = ""
  derive size = "tiny"
  action more(by: number):
    n = size == "tiny" ? by : by * 2
    if size == "base":
      s = "never"
    else:
      s = `${size} ${by}`
    openURL(`https://a.example/${size}`)
  view:
    button `${n} ${s}` press=more(1)
"#,
    )
    .unwrap();
    let Settled {
        plan: after, moved, ..
    } = settle(plan.clone(), &Default::default()).unwrap();
    let at = |plan: &Plan, id: ActionsId, pc| {
        let body = plan.code(plan.action(id).body);
        let i = instructions(body).map(Result::unwrap).find(|i| i.pc == pc);
        i.map(|i| (i.op, i.args[0]))
    };
    assert_eq!(moved.len(), 3);
    for (&(id, to), &from) in &moved {
        assert!(to < from, "{to} {from}");
        assert_eq!(at(&after, id, to), at(&plan, id, from));
    }
}

#[test]
fn nested_choices_can_drop_a_local_on_each_side() {
    let mut asm = Asm::new();
    let (right, last, end, done) = (asm.label(), asm.label(), asm.label(), asm.label());
    asm.number(7.)
        .bind_local()
        .load_param(0)
        .jump_if_false(right);
    asm.load_param(1).jump_if_false(last);
    asm.number(1.).drop_local().jump(end);
    asm.place(last)
        .load_local(0)
        .drop_local()
        .place(end)
        .jump(done);
    asm.place(right).load_local(0).drop_local().place(done);
    let plan = Plan::default();
    let body = Body::read(&plan, &asm.finish(), &[], &mut Derives::default()).unwrap();
    let (out, _) = body.assemble(&[], &mut |_| unreachable!());
    let bytes = out.finish();
    let numbers: Vec<_> = instructions(&bytes)
        .map(Result::unwrap)
        .filter(|i| i.op == Opcode::Number)
        .map(|i| i.number)
        .collect();
    assert_eq!(numbers, [1., 7., 7.]);
}

#[test]
fn a_live_choice_with_one_boolean_result_drops_only_plain_reads() {
    let source = r#"component App:
  state visible = true
  state n = 1
  action flip:
    visible = !visible
    n = 1 - n
  view:
    column:
      button "Flip" press=flip
      if visible && false:
        text "omitted"
      if visible || true:
        text "always"
      if visible && true:
        text "sometimes"
      if 1 / n > 0 && false:
        text "checked"
      if (1 / n > 0) == (visible && false):
        text "prior operand"
"#;
    let (before, after) = settled(source);
    assert!(decides(&before));
    let answers: Vec<_> = after
        .regions
        .iter()
        .filter(|r| r.kind == RegionKind::When)
        .map(|r| crate::baked_arms::branch(&after, r.subject))
        .collect();
    assert_eq!(answers, [Some(1), Some(0), None, None, None]);
}

#[test]
fn a_fixed_enum_action_keeps_only_its_selected_writes() {
    let source = r#"enum Tone = Warm | Cool
component App:
  state tone = Tone.Cool
  state label = ""
  action pick(next: Tone):
    if next == Tone.Warm:
      label = "red"
    else:
      label = "blue"
    if Tone.Cool != next:
      tone = next
  action fixed:
    pick(Tone.Warm)
  action live:
    pick(tone)
  view:
    column:
      button label press=fixed
      button "Live" press=live
"#;
    let (before, after) = settled(source);
    let check = |plan: &Plan, name: &str| {
        let action = plan
            .actions
            .iter()
            .find(|a| plan.str(a.name).split('#').next() == Some(name))
            .unwrap();
        let code = instructions(plan.code(action.body)).map(Result::unwrap);
        let mut literals = Vec::new();
        let mut branches = 0;
        for i in code {
            match i.op {
                Opcode::JumpIfFalse => branches += 1,
                Opcode::Str => literals.push(plan.str(StrId(i.args[0] as u32)).to_owned()),
                _ => {}
            }
        }
        (branches, literals)
    };
    assert_eq!(check(&before, "fixed").0, 2);
    assert_eq!(
        check(&after, "fixed"),
        (0, vec!["Warm".into(), "red".into()])
    );
    assert_eq!(check(&after, "live"), check(&before, "live"));
}
