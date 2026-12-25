//! Conditions that are constant where a component is used.

/// The page is the one without the condition: with the taken arm in its place, or with nothing.
#[test]
fn a_constant_condition_publishes_like_its_arm_written_alone() {
    type Page = (usize, bool, usize, &'static str);
    let build = |(uses, live, badges, ty): Page, shape: &str, child: &str, arm: &str| {
        let (state, press) = if live {
            (
                "  state count = 0\n  action more:\n    count = count + 1\n",
                "      button `${count}` press=more\n",
            )
        } else {
            ("", "")
        };
        let icons = "      Icon(name=\"cart\")\n".repeat(uses) + &"      Badge()\n".repeat(badges);
        let source = format!(
            r#"component App:
{state}  view:
    column:
{icons}{press}
component Icon(name: {ty}):
  view:
    {shape}
{arm}
component Badge:
  view:
    text "new"
component Child:
{child}"#
        );
        crate::expr_tests::build(&source).unwrap_or_else(|error| panic!("{error}\n{source}"))
    };
    let svg = "svg viewBox=\"0 0 24 24\":\n      rect width=3 height=3";
    let column = "column:\n      text \"icon\"";
    for (shape, child) in [
        (
            svg,
            "  state ink = \"red\"\n  view:\n    circle r=8 fill=ink\n",
        ),
        (
            column,
            "  state ink = \"red\"\n  view:\n    column width=40 background-color=ink\n",
        ),
        (column, "  state name = \"a\"\n  view:\n    text name\n"),
        (
            column,
            "  state n = 0\n  action add:\n    n = n + 1\n  view:\n    button `n${n}` press=add\n",
        ),
    ] {
        // Two uses share the body of a component whose child is a plain style, a text or a button.
        let shared = !child.contains("=ink");
        for (uses, live) in [(1, false), (1, true), (2, false), (2, true)] {
            if uses == 2 && !shared {
                continue;
            }
            let conditions = [
                ("true", true),
                ("false", false),
                ("name == \"cart\"", true),
                ("name == \"search\"", false),
            ];
            // A shared body does not know its arguments. On a live page a dead arm can keep a body
            // from being shared.
            let known = match (uses, live) {
                (1, _) => 4,
                (_, false) => 2,
                _ => 1,
            };
            // The checker leaves a component used eight times unexpanded.
            for (badges, ty) in [
                (0, "string"),
                (8, "string"),
                (0, "enum<\"cart\", \"search\">"),
            ] {
                let page = (uses, live, badges, ty);
                let publish = |arm: &str| build(page, shape, child, arm);
                let (alone, without) = (publish("      Child()\n"), publish(""));
                for (condition, taken) in &conditions[..known] {
                    let html = publish(&format!("      if {condition}:\n        Child()\n"));
                    let expected = if *taken { &alone } else { &without };
                    assert!(html == *expected, "{page:?} if {condition}\n{child}");
                }
            }
        }
    }
}

/// The check of the full plan gives such a state to the page.
#[test]
fn a_state_that_cannot_start_in_an_arm_that_never_shows_leaves_the_page_alone() {
    let page = |dead: &str| {
        crate::expr_tests::build(&format!(
            r#"component App:
  state n = -1
  view:
    column:
      svg viewBox="0 0 24 24":
        if true:
          Dot()
{dead}
component Dot:
  state ink = "red"
  view:
    circle r=8 fill=ink
component Rows(count: number):
  state rows = range(count)
  view:
    text rows.length.toString()
"#
        ))
        .unwrap()
    };
    assert_eq!(page("      if false:\n        Rows(count=n)\n"), page(""));
}
