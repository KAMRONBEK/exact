//! Which calls share a body when a command names an `id`.
use super::lower_with_options;

const PARTS: &str = r#"component MyBtn(label: string, id: string = ""):
  slot
  state down = false
  action pressDown:
    down = true
  view:
    button id=id appearance="none" pointerdown=pressDown aria-label=label:
      children
component Named(name: string):
  view:
    MyBtn(label=name, id=name):
      text name
component Provided(name: string):
  inject:
    key: string
  view:
    MyBtn(label=name, id=key):
      text name
component Kind(kind: string):
  view:
    Named(name=`field-${kind}`)
component Leaf(label: string):
  view:
    text label
"#;

/// A page with this target, these calls and this many others.
fn page(target: &str, calls: &str, others: usize) -> String {
    let others = "      Leaf(label=\"leaf\")\n".repeat(others);
    format!(
        r#"component App:
  provide:
    key = "a"
  state live = "live"
  action go:
    live = "later"
    focus("{target}")
  view:
    column:
      button "Go" press=go
      button "Other" id="other"
{others}{calls}{PARTS}"#
    )
}

/// The shared `MyBtn` calls of that page.
fn shared(target: &str, calls: &str, others: usize, options: crate::LowerOptions) -> usize {
    shared_in(&page(target, calls, others), options)
}

/// The shared `MyBtn` calls of an app.
fn shared_in(source: &str, options: crate::LowerOptions) -> usize {
    let (plan, _) = lower_with_options(source, None, crate::ComponentTier::Frames, options);
    (plan.component_uses.iter())
        .filter(|call| plan.str(plan.component_defs[call.def.0 as usize].name) == "MyBtn")
        .count()
}

fn web() -> crate::LowerOptions {
    crate::LowerOptions {
        web_target: true,
        ..Default::default()
    }
}

fn buttons<const N: usize>(ids: [&str; N]) -> String {
    let call = |id: &str| format!("      MyBtn(label=\"b\"{id}):\n        text \"b\"\n");
    ids.map(call).concat()
}

/// From eight calls on, the type pass leaves `Leaf` unexpanded.
const OTHERS: [usize; 4] = [0, 7, 8, 40];

#[test]
fn the_number_of_other_calls_does_not_decide_whether_an_id_is_shared() {
    let row = |body: &str| format!("      for i in [\"1\", \"2\"] key=i:\n        column:\n{body}");
    let indent = |calls: String| calls.replace("      MyBtn", "          MyBtn");
    let indent = |calls: String| indent(calls).replace("        text", "            text");
    let cases = [
        ("other", buttons(["", ""]), 2),
        ("other", buttons([", id=\"\"", ""]), 2),
        ("a", buttons([", id=\"a\"", ", id=\"b\""]), 2),
        ("a", buttons([", id=\"a\"", ""]), 2),
        ("live", buttons([", id=live", ", id=\"b\""]), 2),
        // Only the calls that repeat an `id` are copies.
        ("a", buttons([", id=\"a\"", ", id=\"a\"", "", ""]), 2),
        ("a", buttons([", id=\"other\"", ", id=\"b\"", ""]), 2),
        ("a", buttons([", id=`${\"a\"}`", ", id=\"a\"", "", ""]), 2),
        ("a", row(&indent(buttons([", id=\"a\"", "", ""]))), 2),
        ("a", row(&indent(buttons([", id=i", ", id=`b-${i}`"]))), 2),
    ];
    for (target, calls, expected) in &cases {
        for others in OTHERS {
            assert_eq!(
                shared(target, calls, others, web()),
                *expected,
                "{others} {calls}"
            );
        }
    }
}

/// A wrapper passes its prop on as the `id`, so its own calls decide.
#[test]
fn a_wrapper_shares_unless_its_call_repeats_an_id() {
    for (names, shares) in [(["a", "b"], true), (["a", "a"], false)] {
        let calls = names.map(|name| format!("      Named(name=\"{name}\")\n"));
        for others in OTHERS {
            let shared = shared("a", &calls.concat(), others, web());
            assert_eq!(shared > 0, shares, "{others} {names:?}");
        }
    }
}

/// A template in an argument is as fixed as the props it reads.
#[test]
fn a_template_argument_names_a_fixed_id() {
    for (kinds, shares) in [(["a", "b"], true), (["a", "a"], false)] {
        let calls = kinds.map(|kind| format!("      Kind(kind=\"{kind}\")\n"));
        for others in OTHERS {
            let shared = shared("field-a", &calls.concat(), others, web());
            assert_eq!(shared > 0, shares, "{others} {kinds:?}");
        }
    }
}

/// Several visits of one route can be open in an authored loop over the stack.
#[test]
fn an_authored_stack_repeats_the_ids_of_its_screens() {
    for (id, expected) in [("", 2), (", id=\"a\"", 0), (", id=`a-${e.id}`", 2)] {
        for others in OTHERS {
            let others = "      Leaf(label=\"leaf\")\n".repeat(others);
            let call = format!("            MyBtn(label=\"b\"{id}):\n              text \"b\"\n");
            let source = format!(
                r#"routes nav:
  doc "/"
component App:
  action go:
    focus("a")
  view:
    column:
      button "Go" press=go
{others}      for e in stack(nav) key=e.id:
        if e.name == "doc":
          column navigationKey=`${{e.id}}`:
{call}{call}{PARTS}"#
            );
            assert_eq!(shared_in(&source, web()), expected, "{id}");
        }
    }
}

/// Expansion can fold these to a fixed id, so equal ones stay inline and the publisher names them.
#[test]
fn an_id_that_expansion_can_fold_counts_as_fixed() {
    let calls = ["p", "q"].map(|kind| format!("      Made(kind=\"{kind}\")\n"));
    let row = "      for i in [\"1\", \"2\"] key=i:\n        Made(kind=\"a\")\n";
    for (id, derive, shares) in [
        ("made", "  derive made = kind\n", true),
        (
            "made",
            "  derive made = `${half}a`\n  derive half = kind\n",
            true,
        ),
        ("(\"x-\" + kind)", "", true),
        // These can equal any fixed id, so no call shares.
        ("(kind == \"a\" ? \"a\" : \"b\")", "", false),
        ("key", "", false),
    ] {
        let made = format!(
            "component Made(kind: string):\n{derive}  view:\n    MyBtn(label=kind, id={id}):\n      text kind\n"
        );
        for others in OTHERS {
            let count = |calls: &str| {
                let source = page("a", calls, others) + &made + "data key: string = \"a\"\n";
                shared_in(&source, web())
            };
            assert_eq!(count(&calls.concat()) > 0, shares, "{id}");
            assert_eq!(count(row), 0, "{id} {derive}");
        }
    }
}

/// Each derive reads the one before it twice, so tracing every read would not end.
#[test]
fn a_chain_of_derives_is_traced_within_a_bound() {
    let chain: String = (1..40)
        .map(|n| format!("  derive d{n} = `${{d{}}}${{d{}}}`\n", n - 1, n - 1))
        .collect();
    let calls = "      Long(kind=\"p\")\n      Long(kind=\"q\")\n";
    let long = format!(
        "component Long(kind: string):\n  derive d0 = kind\n{chain}  view:\n    MyBtn(label=kind, id=d39):\n      text kind\n"
    );
    assert_eq!(shared_in(&(page("a", calls, 8) + &long), web()), 0);
}

/// The costs report gives this reason when no call of a component can share either.
#[test]
fn the_reason_names_a_repeated_id() {
    let row = "      for i in [\"1\", \"2\"] key=i:\n        MyBtn(label=i, id=\"a\"):\n          text i\n";
    let options = crate::LowerOptions {
        capture_framing_census: true,
        ..web()
    };
    let source = page("a", &row.repeat(2), 0);
    let (_, census) = lower_with_options(&source, None, crate::ComponentTier::Frames, options);
    let components = census.unwrap().components;
    let button = components.iter().find(|c| c.name == "MyBtn").unwrap();
    assert_eq!(button.rejection_reason.as_deref(), Some("repeated-id"));
}

/// The calls do not show the literal that a provider passes.
#[test]
fn an_injected_id_stays_inline() {
    let calls = "      Provided(name=\"one\")\n      Provided(name=\"two\")\n";
    for others in OTHERS {
        assert_eq!(shared("a", calls, others, web()), 0, "{others}");
    }
}

/// These hosts find the element when the command runs.
#[test]
fn a_repeated_id_shares_where_the_command_finds_it_at_run_time() {
    let calls = buttons([", id=\"a\"", ", id=\"a\""]);
    let mounted = crate::LowerOptions {
        web_mounted_references: true,
        ..web()
    };
    for options in [mounted, Default::default()] {
        assert_eq!(shared("a", &calls, 8, options), 2);
    }
}
