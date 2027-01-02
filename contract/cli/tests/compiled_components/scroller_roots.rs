//! A component whose root is a `list` or a `scroll`, or an `if` with one in an arm.

use super::bare_actions::{shares_alike, uses};
use super::framed_bodies::lowered_for;
use super::{accepted, assert_both_refused, compare, compile_both_source, Outcome};
use exact_kernel_style::NodeType;
use exact_plan::Plan;

const LISTS: &str = r#"component App:
  state end = false
  state items = ["x", "y"]
  state log = ""
  action flip:
    end = !end
  action add:
    items = items.concat([`n${items.length}`])
  action pick(id: string):
    log = `${log}${id} `
  view:
    column:
      text log
      button "Flip" press=flip testId="flip"
      button "Add" press=add testId="add"
      Rows(id="a", items=items, end=end, pick=pick)
      Rows(id="b", items=["x"], end=!end, pick=pick)
      row:
        Rows(id="c", items=items, end=end, pick=pick)
      for id in ["d", "e"] key=id:
        Rows(id=id, items=items, end=end, pick=pick)
component Rows(id: string, items: string[], end: bool, pick: action(string)):
  state picked = ""
  action choose(item: string):
    picked = item
    pick(`${id}-${item}`)
  view:
VIEW
"#;

const LIST: &str = r#"    list id=id height=120 STYLE:
      for item in items key=item:
        button press=choose(item) testId=`${id}-${item}` appearance="none":
          text `${item}${picked === item ? "!" : ""}`
"#;

const STEPS: &str = r#"test "rows and arms":
  tap "a-y"
  tap "c-x"
  tap "add"
  tap "a-n2"
  tap "d-n2"
  tap "flip"
  tap "b-x"
  tap "a-x"
  tap "add"
  tap "flip"
  tap "e-n3"
"#;

fn lists(view: &str) -> String {
    let view = view.replace("===", "==");
    LISTS.replace("VIEW\n", view.trim_end_matches('\n'))
}

/// `view` one level deeper, as the arm of an `if`.
fn arm(view: &str) -> String {
    view.lines().map(|line| format!("  {line}\n")).collect()
}

#[test]
fn a_list_at_the_root_shares_one_body() {
    for style in ["listStyle=\"none\"", ""] {
        let view = LIST
            .replace(" STYLE", &format!(" {style}"))
            .replace(" :", ":");
        let source = format!("{}\n{STEPS}", lists(&view));
        shares_alike(style, &source, &[("Rows", 4)]);
    }
}

#[test]
fn an_if_with_a_scroller_in_each_arm_shares_one_body() {
    let list = LIST.replace("STYLE", "listStyle=\"none\"");
    let scroll = "    scroll max-height=90:\n      column:\n".to_owned()
        + &arm(list.split_once('\n').unwrap().1);
    let view = format!("    if end:\n{}    else:\n{}", arm(&scroll), arm(&list));
    let source = format!("{}\n{STEPS}", lists(&view));
    shares_alike("arms", &source, &[("Rows", 4)]);
}

/// Each of these lowers by what is around the call, or by what the call gives.
#[test]
fn a_scroller_that_reads_its_place_stays_inline() {
    let page = |calls: &str, props: &str, view: &str| {
        format!(
            "component App:\n  view:\n    column height=400:\n{calls}component Box({props}):\n  view:\n{view}"
        )
    };
    let two = "      Box(n=1)\n      Box(n=2)\n";
    for (name, calls, view) in [
        (
            "bounded by the page",
            two,
            "    scroll flex=\"0 1 auto\" min-height=0:\n      text `${n}`\n",
        ),
        ("bounded by the call", two, "    scroll flex=n:\n      text `${n}`\n"),
        (
            "a window that can scroll with the page",
            two,
            "    list virtualized=true max-height=\"none\":\n      for i in [n] key=i:\n        text `${i}`\n",
        ),
        (
            "a grouped list with a value of the call on a row",
            two,
            "    list listStyle=\"inset-grouped\" height=90:\n      section:\n        row height=n:\n          text \"x\"\n",
        ),
        (
            "a grouped list with a row that the call chooses",
            two,
            "    list listStyle=\"inset-grouped\" height=90:\n      section:\n        text \"x\"\n        if n > 1:\n          row:\n            text \"y\"\n",
        ),
        (
            "a safe area around the call",
            "      column -exact-safe-area-ignore=\"container\":\n        Box(n=1)\n        Box(n=2)\n",
            "    list height=90:\n      text `${n}`\n",
        ),
    ] {
        let source = page(calls, "n: number", view);
        let (shared, inline) = accepted(&source);
        assert!(shared.component_uses.is_empty(), "{name}: {:?}", uses(&shared));
        assert_eq!(shared.encode(), inline.encode(), "{name}");
    }
}

#[test]
fn an_unbounded_scroll_is_refused_as_in_an_expanded_call() {
    let source = r#"component App:
  view:
    column:
      Box(n=1)
      Box(n=2)
component Box(n: number):
  view:
    scroll:
      text `${n}`
"#;
    assert_both_refused(
        compile_both_source(source).unwrap(),
        "lower-scroll-unbounded",
    );
}

/// A page with four calls of a component that draws its `children`. The body has a place of its
/// own for boxes that leave the flow, as every shared scroller with `children` has.
fn boxes(body: &str, children: &str) -> String {
    let nest = |text: &str, by: usize| -> String {
        (text
            .lines()
            .map(|line| format!("{}{line}\n", " ".repeat(by))))
        .collect()
    };
    format!(
        r#"component App:
  state end = false
  state items = ["x", "y"]
  state log = ""
  action flip:
    end = !end
  action add:
    items = items.concat([`n${{items.length}}`])
  action pick(id: string):
    log = `${{log}}${{id}} `
  view:
    column:
      text log
      button "Flip" press=flip testId="flip"
      button "Add" press=add testId="add"
      Box(id="a", end=end, more=pick("a")):
{first}      Box(id="b", end=!end, more=pick("b")):
        text "b"
      Box(id="c", more=pick("c")):
        text "c"
      Box(id="d", end=true, more=pick("d")):
        text "d"
component Row(name: string, pick: action(string)):
  state taps = 0
  action tap:
    taps = taps + 1
    pick(name)
  view:
    button press=tap testId=name appearance="none":
      text `${{name}}${{taps}}`
component Box:
  props:
    id: string
    end: bool = false
    more: action
  slot
{seen}  view:
{body}test "rows and arms":
  tap "x"
  tap "add"
  tap "n2"
  tap "flip"
  tap "y"
  tap "add"
  tap "n3"
"#,
        seen = if body.contains("=seen") { SEEN } else { "" },
        first = nest(children, 8),
        body = nest(body, 4),
    )
}

const ROWS: &str = "for item in items key=item:\n  Row(name=item, pick=pick)";
const PLAIN: &str =
    "for item in items key=item:\n  button item press=pick(item) testId=item appearance=\"none\"";
const SEEN: &str =
    "  action seen(e: IntersectionObserverEntry):\n    if e.isIntersecting:\n      more()\n";
const VIRTUALIZER: &str = "\
if end:
  list id=id height=90 position=\"relative\" scrollFollowEnd=true:
    view height=1 intersect=seen
    children
else:
  list id=id height=90 position=\"relative\":
    children
    view height=1 intersect=seen";

#[test]
fn children_in_a_scroller_share_its_body() {
    let list = "list id=id height=90 position=\"relative\" LOOK:\n  children";
    let scroll = "scroll max-height=90 position=\"relative\":\n  column:\n    children";
    let own = VIRTUALIZER.replace("id=id", "id=id listStyle=\"none\"");
    let shared_rows = format!("{ROWS}\nRow(name=\"z\", pick=pick)");
    for (body, children, calls, rows) in [
        (VIRTUALIZER, PLAIN, 4, 0),
        (&own, &shared_rows, 4, 2),
        // A row of the platform's list stays inline, and one that owns state keeps its call inline.
        (&list.replace(" LOOK", ""), PLAIN, 4, 0),
        (&list.replace(" LOOK", ""), ROWS, 3, 0),
        (
            &list.replace("LOOK", "listStyle=\"none\""),
            &shared_rows,
            4,
            2,
        ),
        (scroll, &shared_rows, 4, 2),
    ] {
        let source = boxes(body, children);
        let mut expected = vec![("Box", calls), ("Row", rows)];
        expected.retain(|(_, count)| *count > 0);
        let tests = contract_syntax::parse(&source).unwrap().tests;
        for web in [true, false] {
            let (shared, inline) = lowered_for(&source, web);
            assert_eq!(uses(&shared), expected, "{body}");
            let plans = (Outcome::Accepted(shared), Outcome::Accepted(inline));
            assert!(compare(body, plans, &tests).unwrap() > 0, "{body}");
        }
    }
}

/// A viewer that draws its `children` beside a `scroll`, which calls components directly.
const VIEWER: &str = r#"component Viewer:
  props:
    id: string
    found: bool = true
    art: string? = none
    like: action
  slot
  state sheet = true
  action toggle:
    sheet = !sheet
  view:
    row position="relative" height=150:
      column width="100%" height="100%":
        if found:
          button "Like" press=like appearance="none" testId=`${id}-like`
          children
        else:
          Loading()
        button "Sheet" press=toggle appearance="none" testId=`${id}-sheet`
        if sheet:
          scroll height=80:
            match art:
              case some(item):
                scroll height=40:
                  Info(art=item)
              case none:
                view
            Comments(target=id)
component Loading:
  view:
    text "loading"
component Info(art: string):
  view:
    column:
      text art
component Comments(target: string):
  state open = false
  action flip:
    open = !open
  view:
    column:
      button "Comments" press=flip appearance="none" testId=`${target}-comments`
      if open:
        text target
"#;

#[test]
fn components_directly_in_a_scroll_share_their_bodies() {
    let source = format!(
        r#"component App:
  state log = ""
  action like(id: string):
    log = `${{log}}${{id}} `
  view:
    column:
      text log
      Viewer(id="a", art=some("one"), like=like("a")):
        text "one"
      Viewer(id="b", found=false, like=like("b")):
        text "two"
      scroll height=90:
        Comments(target="c")
{VIEWER}test "a viewer":
  tap "a-like"
  tap "a-comments"
  tap "b-comments"
  tap "c-comments"
  tap "a-sheet"
  tap "b-sheet"
  tap "a-sheet"
"#
    );
    for web in [true, false] {
        let (shared, inline) = lowered_for(&source, web);
        let calls = uses(&shared);
        assert_eq!(
            calls.iter().find(|(n, _)| *n == "Viewer"),
            Some(&("Viewer", 2)),
            "{calls:?}"
        );
        assert_eq!(
            calls.iter().find(|(n, _)| *n == "Comments"),
            Some(&("Comments", 2)),
            "{calls:?}"
        );
        let tests = contract_syntax::parse(&source).unwrap().tests;
        let plans = (Outcome::Accepted(shared), Outcome::Accepted(inline));
        assert!(compare("viewer", plans, &tests).unwrap() > 0);
    }
    // A zoom reads the element directly inside the scroll.
    let zoomed = r#"component App:
  view:
    column:
      scroll height=90 -exact-max-zoom=4:
        Note(n="a")
      scroll height=90 -exact-max-zoom=4:
        Note(n="b")
component Note(n: string):
  view:
    column width=300 height=200:
      text n
"#;
    assert!(accepted(zoomed).0.component_uses.is_empty());
}

/// The scrollers of a body are in a native plan once, however many calls it has.
#[test]
fn a_native_plan_holds_the_scrollers_of_a_body_once() {
    let body: String = VIRTUALIZER.lines().map(|l| format!("    {l}\n")).collect();
    let feed = format!(
        "component Viewer:\n  props:\n    id: string\n    end: bool = false\n    like: action\n  slot\n{}  view:\n{body}",
        SEEN.replace("more()", "like()")
    );
    for (name, component) in [("list", feed.as_str()), ("viewer", VIEWER)] {
        for uses in [4, 60] {
            let calls: String = (0..uses)
                .map(|i| {
                    // The calls reach every arm of the body.
                    let extra = match i % 2 {
                        _ if name == "list" => "",
                        0 => ", found=false",
                        _ => ", art=some(\"art\")",
                    };
                    format!("      Viewer(id=\"v{i}\", like=like(\"{i}\"){extra}):\n        text \"{i}\"\n")
                })
                .collect();
            let source = format!(
                "component App:\n  state log = \"\"\n  action like(id: string):\n    log = `${{log}}${{id}}`\n  view:\n    column:\n      text log\n{calls}{component}"
            );
            let (shared, copied) = lowered_for(&source, false);
            let held = |plan: &Plan| {
                let scrolls = [NodeType::List as u8, NodeType::ScrollView as u8];
                let nodes = plan.nodes.iter();
                nodes.filter(|n| scrolls.contains(&n.node_type)).count()
            };
            // The list has an arm for each end, and the viewer a scroller in another.
            assert_eq!(held(&shared), 2, "{name} {uses}");
            assert!(held(&copied) >= uses, "{name} {uses}");
            let [shared, copied] = [shared, copied].map(|plan| plan.encode().len());
            println!("{uses} calls of a {name}: {copied} bytes copied, {shared} shared");
        }
    }
}

/// Each call here has a row that its list reads, or a list that reads what is around it.
#[test]
fn a_call_whose_children_and_scroller_read_each_other_stays_inline() {
    let list = "list id=id height=90 position=\"relative\":\n  children";
    let scroll = "scroll max-height=90 position=\"relative\":\n  children";
    let windowed = "list virtualized=true display=\"block\" max-height=\"none\" estimated-item-height=20:\n  for item in items key=item:\n    text item";
    let section = "section:\n  for item in items key=item:\n    text item";
    let delete = "for item in items key=item:\n  row delete=pick(item):\n    text item";
    for (body, children, shared) in [
        (list, section, 3),
        (list, delete, 4),
        (scroll, delete, 4),
        (scroll, windowed, 3),
        (scroll, "Feed(items=items)\nFeed(items=items)", 3),
        (scroll, "scroll height=40:\n  text \"in\"", 4),
        // The children are rows in one arm and not in the other.
        (
            "if end:\n  list height=90:\n    children\nelse:\n  column:\n    children",
            ROWS,
            0,
        ),
        (
            "scroll max-height=90 -exact-max-zoom=4:\n  children",
            "text \"one\"",
            0,
        ),
    ] {
        let mut source = boxes(body, children);
        source.truncate(source.find("test \"").unwrap());
        if children.contains("Feed") {
            source += &format!(
                "component Feed(items: string[]):\n  view:\n    {}\n",
                windowed.replace('\n', "\n    ")
            );
        }
        let (plan, inline) = lowered_for(&source, true);
        let calls = uses(&plan)
            .iter()
            .find(|(name, _)| *name == "Box")
            .map_or(0, |(_, n)| *n);
        assert_eq!(calls, shared, "{body}\n{children}");
        compare(
            children,
            (Outcome::Accepted(plan), Outcome::Accepted(inline)),
            &[],
        )
        .unwrap();
    }
}

/// What a shared and an inline web build of `source` refuse.
fn refusals(source: &str) -> [Option<Vec<(String, String, contract_syntax::Span)>>; 2] {
    let file = contract_syntax::parse(source.split("test \"").next().unwrap()).unwrap();
    let checked = contract_types::check(&file, contract_lower::tags::style).unwrap();
    let analysis = contract_analyze::check(&checked).unwrap();
    [
        contract_lower::ComponentTier::Frames,
        contract_lower::ComponentTier::Inline,
    ]
    .map(|tier| {
        let mut options = contract_lower::LowerOptions::default();
        options.web_target = true;
        let profile = contract_lower::Profile::default();
        contract_lower::lower_all_with_options(
            &checked, &analysis, None, false, profile, None, tier, options, None,
        )
        .err()
        .map(|errors| {
            errors
                .into_iter()
                .map(|e| (e.id.to_string(), e.message, e.span))
                .collect()
        })
    })
}

/// `Outer` has no list of its own: one arm hands its `children` to the list of `Inner`. Both forms
/// lower the children by the checks of a row, so they refuse and draw the same. A native host
/// gives the children one inset, so it copies `Outer`.
#[test]
fn children_that_are_rows_through_a_component_in_one_arm_share_its_body() {
    let page = |child: &str| {
        format!(
            r#"component App:
  state end = false
  state taps = 0
  action flip:
    end = !end
  action tap:
    taps = taps + 1
  view:
    column:
      text `${{taps}}`
      button "Flip" press=flip
      Outer(end=end):
        {child}
      Outer(end=!end):
        text "b"
      Outer(end=false):
        {child}
      Inner():
        text "d"
      Inner():
        text "e"
component Outer(end: bool):
  slot
  view:
    column:
      if end:
        Inner():
          children
      else:
        column:
          children
component Inner:
  slot
  view:
    list height=90:
      children
"#
        )
    };
    let source = page("button \"a\" press=tap");
    let (shared, inline) = lowered_for(&source, true);
    assert_eq!(uses(&shared), [("Inner", 3), ("Outer", 3)]);
    let native = lowered_for(&source, false).0;
    assert!(uses(&native).iter().all(|(name, _)| *name != "Outer"));
    let plans = (Outcome::Accepted(shared), Outcome::Accepted(inline));
    assert!(compare("forwarded", plans, &[]).unwrap() > 0);
    let hover = "view aria-label=\"a\" role=\"group\":\n          :hover:\n            background-color=\"red\"";
    let [shared, inline] = refusals(&page(hover));
    assert_eq!(shared, inline);
    assert!(shared.is_some());
}

/// A native host checks the rows of a list by the first element there that holds the `children`.
#[test]
fn a_native_build_shares_a_list_that_holds_its_children_in_one_element() {
    let list = |look: &str, then: &str, other: &str| {
        format!("list height=90{look}:\n  if end:\n    {then}\n  else:\n    {other}")
    };
    let fixed = "view height=40:\n      children";
    let auto = "view:\n      children";
    let none = " listStyle=\"none\"";
    let arms = format!(
        "if end:\n  list height=90:\n    {}\nelse:\n  list height=90:\n    {}",
        fixed.replace('\n', "\n  "),
        auto.replace('\n', "\n  ")
    );
    for (body, shared) in [
        (list(none, fixed, auto), false),
        (list("", auto, fixed), false),
        (list("", "children", "children"), true),
        (arms, true),
    ] {
        let mut source = boxes(&body, "text \"one\"");
        source.truncate(source.find("test \"").unwrap());
        let plan = lowered_for(&source, false).0;
        let kept = uses(&plan).iter().any(|(name, _)| *name == "Box");
        assert_eq!(kept, shared, "{body}");
    }
}

/// A row of the platform's list takes no hover look of its own, also through a call.
#[test]
fn a_row_among_children_is_a_row_of_the_list() {
    let row = "for item in items key=item:\n  view aria-label=item role=\"group\":\n    :hover:\n      background-color=\"red\"";
    let refused = |look: &str| refusals(&boxes(&format!("list height=90{look}:\n  children"), row));
    let [shared, inline] = refused("");
    assert_eq!(shared, inline);
    assert!(shared.is_some());
    assert_eq!(refused(" listStyle=\"none\""), [None, None]);
}

/// The element around `children` in the component is their parent, not the one around the call.
#[test]
fn children_lower_by_the_element_that_holds_them() {
    let legend = "legend:\n  text \"one\"";
    let search = "input type=\"search\" aria-label=\"find\" hidesNavigationBar=true";
    let scroll = "scroll max-height=90:\n  children";
    for (body, around, children, accepted) in [
        (scroll, "fieldset", legend, false),
        (
            "scroll max-height=90:\n  column:\n    children",
            "fieldset",
            legend,
            false,
        ),
        (
            "list height=90 listStyle=\"none\":\n  children",
            "fieldset",
            legend,
            false,
        ),
        (
            "if end:\n  scroll max-height=90:\n    children\nelse:\n  column:\n    children",
            "fieldset",
            legend,
            false,
        ),
        (
            "scroll max-height=90:\n  fieldset:\n    children",
            "column",
            legend,
            true,
        ),
        (scroll, "header", search, false),
        (scroll, "header", "text \"one\"", true),
    ] {
        let mut source = boxes(body, children);
        let from = source.find("      Box(id=\"a\"").unwrap();
        let to = source.find("      Box(id=\"b\"").unwrap();
        let call = source[from..to].replace("\n      ", "\n        ");
        source.replace_range(from..to, &format!("      {around}:\n  {call}"));
        let [shared, inline] = refusals(&source);
        assert_eq!(shared, inline, "{body}\n{around}");
        assert_eq!(shared.is_none(), accepted, "{body}\n{around}");
    }
}

/// A route finds its scroller by id, and takes the background of a grouped list through a call.
#[test]
fn the_scroller_of_a_route_stays_in_the_route() {
    let page = |route: &str, beside: &str| {
        format!(
            r#"routes nav:
  home "/":
    item "/item"
component App:
  view:
    main navigationKey=`${{top(nav).id}}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}`{route}:
          Box(id="feed")
          Box(id="more")
{beside}component Box(id: string):
  view:
    list id=id height=90:
      text id
"#
        )
    };
    let grouped = "          column:\n            column:\n              list listStyle=\"inset-grouped\":\n                section:\n                  text \"x\"\n";
    for (route, beside, shared) in [
        ("", "", 2),
        (" navigationScroll=\"feed\"", "", 0),
        (" -exact-safe-area-ignore=\"container\"", "", 0),
        ("", grouped, 2),
    ] {
        let source = page(route, beside);
        let (plan, _) = accepted(&source);
        assert_eq!(plan.component_uses.len(), shared, "{route}{beside}");
        if shared > 0 {
            shares_alike("route", &source, &[("Box", shared)]);
        }
    }
}

/// A stateless child with an unbounded `scroll` depends on an enclosing caller's height
/// bound (e.g. `App`'s `column height=600`), so it must not be copied into a framed parent
/// body; truly unbounded nested callers still refuse with `lower-scroll-unbounded` matching
/// inline, while a self-bounded child scroller (`scroll height=120`) still shares cleanly.
#[test]
fn copied_child_scroll_preserves_caller_bound_refuses_unbounded_and_shares_self_bounded() {
    let make = |app_col: &str, child_scroll: &str| {
        format!(
            r#"component App:
  view:
    {app_col}:
      Card(v="a")
      Card(v="b")
component Card(v: string):
  view:
    column min-height=0:
      text "card"
      Note(v=v)
component Note(v: string):
  view:
    column min-height=0 role="note":
      {child_scroll}:
        text v
"#
        )
    };
    // 1. Bounded by `App` (`column height=600`): `Note` stays out of `copied`, `Card` expands
    //    so `scroll` inherits `App`'s height bound with exact shared-vs-inline parity.
    let bounded = make("column height=600", "scroll");
    let pair = super::compile_both_source(&bounded).unwrap();
    let super::Outcome::Accepted(ref shared) = pair.0 else {
        panic!("App height=600 must bound nested scroll");
    };
    assert!(
        shared.component_uses.is_empty(),
        "unbounded child scroll keeps caller inline"
    );
    super::compare("caller-bounded child scroll", pair, &[]).unwrap();

    // 2. Truly unbounded (`App` has no height bound): both shared and inline refuse identically.
    let unbounded = make("column", "scroll");
    let pair_u = super::compile_both_source(&unbounded).unwrap();
    assert!(
        matches!(
            &pair_u,
            (super::Outcome::Refused(a), super::Outcome::Refused(b)) if a == "lower-scroll-unbounded" && a == b
        ),
        "truly unbounded nested scroll must refuse identically: {pair_u:?}"
    );

    // 3. Self-bounded child (`scroll height=120`): `Note` is bounded anywhere, so `Card`
    //    shares cleanly across both callers with exact runtime parity.
    let self_bounded = make("column", "scroll height=120");
    let pair_s = super::compile_both_source(&self_bounded).unwrap();
    let super::Outcome::Accepted(ref shared_s) = pair_s.0 else {
        panic!("self-bounded child scroll must compile");
    };
    assert!(
        !shared_s.component_uses.is_empty(),
        "self-bounded child scroll stays shareable"
    );
    super::compare("self-bounded child scroll", pair_s, &[]).unwrap();
}

#[test]
fn a_virtual_list_with_its_own_height_shares_one_body() {
    let calls: String = (0..10)
        .map(|i| format!("      Feed(id=\"f{i}\", items=items)\n"))
        .collect();
    let source = format!(
        r#"component App:
  state items = ["a", "b", "c", "d", "e", "f"]
  view:
    column:
{calls}component Feed(id: string, items: string[]):
  state selected = ""
  action pick(item: string):
    selected = item
  view:
    list id=id height=90 virtualized=true estimated-item-height=30:
      for item in items key=item:
        button press=pick(item) height=30 appearance="none" testId=`${{id}}-${{item}}`:
          text `${{item}} ${{selected}}`

test "independent selections":
  tap "f0-a"
  tap "f9-b"
"#
    );
    let (shared, inline) = accepted(&source);
    assert!(shared.encode().len() < inline.encode().len());
    shares_alike("virtual list", &source, &[("Feed", 10)]);
}

/// Calls of a feed whose virtualized list draws the loop that each call supplies.
fn feeds(calls: usize, list: &str, first: &str) -> String {
    let rows = "for item in items key=item:\n  button item press=pick(item) height=30 appearance=\"none\" testId=`${item}IN`";
    feeds_with_rows(calls, list, first, rows)
}

fn feeds_with_rows(calls: usize, list: &str, first: &str, rows: &str) -> String {
    let calls: String = (0..calls)
        .map(|i| {
            let rows = if i == 0 { first } else { rows };
            let rows = rows.replace("IN", &i.to_string());
            let rows = rows.replace('\n', "\n        ");
            format!("      Feed(id=\"f{i}\"):\n        {rows}\n")
        })
        .collect();
    format!(
        r#"component App:
  state items = ["a", "b", "c", "d", "e", "f"]
  state log = ""
  action pick(item: string):
    log = `${{log}}${{item}} `
  action add:
    items = items.concat([`n${{items.length}}`])
  view:
    column:
      text log
      button "Add" press=add testId="add"
{calls}component Row(name: string, id: string):
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    button press=tap height=30 appearance="none" testId=id:
      text `${{name}} ${{taps}}`
component Feed(id: string):
  slot
  state more = 0
  action show:
    more = more + 1
  view:
    column:
      button `More ${{more}}` press=show testId=`${{id}}-more`
      list id=id {list}:
        children
"#
    )
}

const WINDOW: &str = r#"height=90 listStyle="none" virtualized=true estimated-item-height=30"#;
const LABELS: &str = "for item in items key=item:\n  text item height=30";

fn feed_calls(plan: &Plan) -> usize {
    let calls = uses(plan);
    let feed = calls.iter().find(|(name, _)| *name == "Feed");
    feed.map_or(0, |(_, calls)| *calls)
}

#[test]
fn a_plan_holds_a_virtual_list_around_children_once() {
    let held = |plan: &Plan| {
        let nodes = plan.nodes.iter();
        nodes
            .filter(|n| n.node_type == NodeType::List as u8)
            .count()
    };
    for calls in [1, 10, 50] {
        let source = feeds(calls, WINDOW, LABELS);
        for web in [true, false] {
            let (shared, copied) = lowered_for(&source, web);
            assert_eq!((held(&shared), held(&copied)), (1, calls), "web {web}");
            let [shared, copied] = [shared, copied].map(|plan| plan.encode().len());
            println!("{calls} calls, web {web}: {copied} bytes copied, {shared} shared");
            assert!(shared <= copied);
        }
    }
}

#[test]
fn calls_supply_the_rows_of_one_virtual_list() {
    let steps = r#"
test "rows of two calls":
  tap "a1"
  tap "f0-more"
  tap "b0"
  tap "b0"
  tap "add"
  tap "g-more"
  tap "c1"
"#;
    let row = "Row(name=item, id=`${item}IN`)";
    for row in [format!("column:\n    {row}"), row.to_owned()] {
        let rows = format!("for item in items key=item:\n  {row}");
        let own = rows.replace("IN", "1");
        let second = format!(
            "      Feed(id=\"g\"):\n        {}\n",
            own.replace('\n', "\n        ")
        );
        let page = feeds(1, WINDOW, &rows);
        let source = page.replacen("component Row", &(second + "component Row"), 1) + steps;
        let tests = contract_syntax::parse(&source).unwrap().tests;
        for web in [true, false] {
            let (shared, inline) = lowered_for(&source, web);
            assert_eq!(feed_calls(&shared), 2, "{row}");
            let plans = (Outcome::Accepted(shared), Outcome::Accepted(inline));
            let steps = compare(&row, plans, &tests).unwrap();
            assert!(steps > 0, "{row}");
        }
    }
}

#[test]
fn repeated_stateful_row_roots_keep_their_feed_shared() {
    let row = "for item in items key=item:\n  Row(name=item, id=`${item}IN`)";
    let source = feeds_with_rows(16, WINDOW, row, row);
    for web in [true, false] {
        let (shared, copied) = lowered_for(&source, web);
        assert_eq!(feed_calls(&shared), 16);
        assert!(shared.encode().len() < copied.encode().len());
    }
}

/// The calls share one list, so each of these keeps its own: a list that reads its rows, or a row
/// that a page has to build whole.
#[test]
fn a_virtual_list_that_differs_by_call_stays_inline() {
    let row =
        |attrs: &str| format!("for item in items key=item:\n  column {attrs}:\n    text item");
    let kept = WINDOW.to_owned() + " keep-mounted=[\"a\"]";
    let unknown = WINDOW.replace(" estimated-item-height=30", "");
    let filling = WINDOW.replace("height=90", "flex=1 min-height=0");
    let whole = WINDOW.replace("height=90", "height=\"100%\"");
    let fixed = row("height=30");
    let [block, snaps] = ["display=\"block\"", "scroll-snap-type=\"y mandatory\""]
        .map(|own| format!("{WINDOW} {own}"));
    let bordered = WINDOW.to_owned() + " border-width=1";
    let tall = "height=(log == \"\" ? 30 : 40)";
    for (list, first, shared) in [
        (WINDOW, fixed.clone(), 3),
        (WINDOW, row("width=\"100%\""), 3),
        (&filling, fixed.clone(), 3),
        (&whole, fixed.clone(), 3),
        (&kept, fixed.clone(), 0),
        (&unknown, fixed.clone(), 0),
        (&block, fixed.clone(), 0),
        (&snaps, fixed.clone(), 0),
        (WINDOW, row("min-height=\"50%\""), 2),
        (WINDOW, row("min-height=20 margin-top=4"), 3),
        (WINDOW, row("max-height=40"), 2),
        (WINDOW, row(tall), 3),
        (WINDOW, row(&format!("{tall} margin-top=4")), 2),
        (WINDOW, row(&format!("{tall} min-height=20")), 2),
        (&bordered, fixed.clone(), 3),
        (&bordered, row(""), 3),
        (&bordered, row(tall), 2),
        (
            WINDOW,
            row("display=(log == \"\" ? \"flex\" : \"none\")"),
            2,
        ),
    ] {
        let source = feeds(3, list, &first);
        for web in [true, false] {
            let (plan, inline) = lowered_for(&source, web);
            assert_eq!(feed_calls(&plan), shared, "{list}\n{first}");
            let plans = (Outcome::Accepted(plan), Outcome::Accepted(inline));
            compare(&first, plans, &[]).unwrap();
        }
    }
}

#[test]
fn a_call_that_supplies_no_single_loop_is_refused_as_a_copy_is() {
    for first in [
        "text \"head\"".to_owned(),
        format!("text \"head\"\n{LABELS}"),
        format!("{LABELS}\n{LABELS}"),
        "for item in items key=item:\n  text item\n  text item".to_owned(),
        "for item in items key=item:\n  if item == \"a\":\n    text item".to_owned(),
        "for item in items key=item:\n  text item position=\"absolute\"".to_owned(),
    ] {
        let [shared, inline] = refusals(&feeds(2, WINDOW, &first));
        assert!(inline.is_some(), "{first}");
        assert_eq!(shared, inline, "{first}");
    }
}

#[test]
fn fixed_views_beside_a_virtual_loop_share_the_body() {
    let feed = feeds(4, WINDOW, LABELS);
    for body in [
        "view height=1\n        children",
        "children\n        view height=2",
        "view height=1\n        children\n        view height=2",
    ] {
        let source = feed.replace("children", body);
        for web in [false, true] {
            let (shared, copied) = lowered_for(&source, web);
            assert_eq!((feed_calls(&shared), feed_calls(&copied)), (4, 0));
        }
    }
    for mark in [
        "view height=0",
        "view height=more",
        "if more > 0:\n          view height=1",
        "view height=1:\n          text \"Title\"",
    ] {
        let source = feed.replace("children", &format!("{mark}\n        children"));
        for errors in refusals(&source) {
            assert_eq!(errors.unwrap()[0].0, "lower-collection-template");
        }
    }
    let kept = WINDOW.to_owned() + " keep-mounted=[1]";
    let source = feeds(2, &kept, LABELS);
    let marked = source.replace("children", "view height=1\n        children");
    for [plain, marked] in std::iter::zip(refusals(&source), refusals(&marked)).map(<[_; 2]>::from)
    {
        let [plain, marked] = [plain, marked].map(|errors| {
            let (id, message, _) = errors.unwrap().swap_remove(0);
            (id, message)
        });
        assert_eq!(plain.0, "lower-attr-type");
        assert_eq!(marked, plain);
    }
}

#[test]
fn visible_keys_follow_the_loop_of_each_call() {
    let source = r#"type Port = { visibleKeys: string[] }
type Geo = { scroll: Port? }
component App:
  resource g = exactGeometry("f1") as shape Geo
  view:
    column:
      Feed(id="f0"):
        for item in ["a", "b"] key=item:
          text item height=30
      Feed(id="f1"):
        for item in [3, 4] key=item:
          text `${item}` height=30
component Feed(id: string):
  slot
  view:
    list id=id height=90 listStyle="none" virtualized=true estimated-item-height=30:
      children
"#;
    assert_both_refused(compile_both_source(source).unwrap(), "lower-visible-keys");
    let marked = source.replace("      children", "      view height=1\n      children");
    for errors in refusals(&marked) {
        assert_eq!(errors.unwrap()[0].0, "lower-visible-keys");
    }
    let valid = source.replace("visibleKeys: string[]", "visibleKeys: number[]");
    let (shared, _) = accepted(&valid);
    assert_eq!(uses(&shared), [("Feed", 2)]);
}

#[test]
fn a_shared_body_cannot_hide_a_third_virtual_list() {
    let source = r#"component App:
  view:
    column:
      Feed(count=1)
      Feed(count=2)
      list height=200 virtualized=true listStyle="none":
        for i in range(4) key=i:
          column:
            list height=100 virtualized=true listStyle="none":
              for j in range(4) key=j:
                column:
                  Feed(count=j)
component Feed(count: number):
  view:
    list height=60 virtualized=true:
      for n in range(count) key=n:
        text `${n}` height=30
"#;
    assert_both_refused(
        compile_both_source(source).unwrap(),
        "lower-collection-depth",
    );
}

#[test]
fn visible_keys_follow_the_list_id_at_each_call() {
    let source = r#"type Port = { visibleKeys: string[] }
type Geo = { scroll: Port? }
component App:
  resource g = exactGeometry("f1") as shape Geo
  view:
    column:
      Feed(id="f0", items=[1, 2])
      Feed(id="f1", items=[3, 4])
component Feed(id: string, items: number[]):
  view:
    list id=id height=90 virtualized=true:
      for item in items key=item:
        text `${item}` height=30
"#;
    assert_both_refused(compile_both_source(source).unwrap(), "lower-visible-keys");
    let valid = source.replace("visibleKeys: string[]", "visibleKeys: number[]");
    let (shared, _) = accepted(&valid);
    assert_eq!(uses(&shared), [("Feed", 2)]);
}

#[test]
fn a_list_shares_with_calls_that_draw_the_same_kind_of_rows() {
    let page = r#"component App:
  view:
    column:
      Feed():
        section:
          text "a"
      Feed():
        section:
          text "b"
      Feed():
        text "c"
      Feed():
        text "d"
component Feed:
  slot
  view:
    list height=90:
      children
"#;
    let own = r#"component App:
  view:
    column:
      Feed(label="a")
      Feed(label="b")
component Feed(label: string):
  view:
    list listStyle="inset-grouped" height=90:
      section:
        text label
"#;
    for (source, defs, calls) in [(page, 2, 4), (own, 1, 2)] {
        for web in [false, true] {
            let (shared, inline) = lowered_for(source, web);
            assert_eq!(shared.component_defs.len(), defs, "{source}");
            assert_eq!(shared.component_uses.len(), calls, "{source}");
            compare(
                "lists",
                (Outcome::Accepted(shared), Outcome::Accepted(inline)),
                &[],
            )
            .unwrap();
        }
    }
}

/// The calls of `Box` that share a body in a native build and in a web build.
fn shared_boxes(source: &str) -> [usize; 2] {
    [false, true].map(|web| {
        let (plan, _) = lowered_for(source, web);
        let found = uses(&plan).into_iter().find(|(name, _)| *name == "Box");
        found.map_or(0, |(_, calls)| calls)
    })
}

/// The web has one space between the sections of a shared window, and one id for a supplied header.
#[test]
fn a_web_list_shares_only_sections_with_the_same_fixed_labels() {
    let window = "list height=90 listStyle=\"inset-grouped\" virtualized=true estimated-item-height=40:\n      children\n";
    let fixed = window.replace(" virtualized=true estimated-item-height=40", "");
    let twice = format!(
        "column:\n      {}      {}",
        fixed.replace("\n      ", "\n        "),
        fixed.replace("\n      ", "\n        ")
    );
    let titled = "header:\n  text `Day ${n}`\ntext \"Row\"";
    let chosen = "header:\n  if open:\n    text `Day ${n}`\ntext \"Row\"";
    let named = "header id=\"title\":\n  text \"Day\"\ntext \"Row\"";
    let closed = "header:\n  text `Day ${n}`\ntext \"Row\"\nfooter:\n  text \"End\"";
    let bare = "text \"Row\"";
    for (list, sections, guard, web) in [
        (window, [titled, titled], "", 2),
        (window, [closed, closed], "", 2),
        (window, [bare, bare], "", 2),
        (window, [titled, chosen], "", 0),
        (window, [chosen, chosen], "", 0),
        (window, [titled, bare], "", 0),
        (window, [titled, closed], "", 0),
        (window, [titled, named], "", 0),
        (&fixed, [titled, chosen], "", 2),
        (&fixed, [titled, named], "", 0),
        (&fixed, [titled, titled], "for g in range(2) key=g:", 0),
        (&twice, [titled, titled], "", 0),
    ] {
        let nest = |text: &str, by: usize| -> String {
            text.lines()
                .map(|line| format!("{:by$}{line}\n", ""))
                .collect()
        };
        let calls: String = (sections.iter())
            .map(|section| {
                let fill = format!("for n in range(9) key=n:\n  section:\n{}", nest(section, 4));
                format!("Box():\n{}", nest(&fill, 2))
            })
            .collect();
        let calls = match guard {
            "" => nest(&calls, 6),
            _ => format!("      {guard}\n{}", nest(&calls, 8)),
        };
        let source = format!("component App:\n  state open = true\n  action flip:\n    open = !open\n  view:\n    column:\n      button \"Flip\" press=flip\n{calls}component Box:\n  slot\n  view:\n    {list}");
        let shared = shared_boxes(&source);
        assert_eq!(shared[1], web, "{source}");
        // A native window in a loop stays there, and a fixed list does not read its place.
        assert_eq!(shared[0], 2, "{source}");
    }
}

/// Only a component that can hold the first scroller of a route reads whether the route has a
/// grouped list.
#[test]
fn a_component_without_a_scroller_shares_beside_a_grouped_list() {
    for (body, shared) in [
        ("column class=Tall:\n      text name", 2),
        ("column:\n      if name == \"a\":\n        column class=Tall:\n          text name\n      else:\n        text name", 2),
        ("scroll height=40:\n      text name", 2),
        ("column:\n      if name == \"a\":\n        scroll height=40:\n          text name\n      else:\n        text name", 0),
        ("column:\n      if name == \"a\":\n        column class=Scrolls:\n          text name\n      else:\n        text name", 0),
    ] {
        let source = format!("routes nav:\n  home \"/\"\nstyle Tall:\n  height=40\nstyle Scrolls:\n  height=40\n  overflow-y=\"auto\"\ncomponent App:\n  view:\n    column navigationKey=`${{top(nav).id}}`:\n      Box(name=\"a\")\n      Box(name=\"b\")\n      list listStyle=\"inset-grouped\" height=90:\n        section:\n          text \"x\"\ncomponent Box(name: string):\n  view:\n    {body}\n");
        assert_eq!(shared_boxes(&source), [shared; 2], "{source}");
    }
}

/// A web page without routes keeps the sections of a copy as HTML, and no web list draws a swipe.
#[test]
fn a_grouped_list_shares_where_that_saves_bytes() {
    let texts = "      section:\n        text name\n";
    let rich = "      section:\n        header:\n          text name\n        row:\n          text \"Name\"\n          text name\n";
    let grouped = "list height=90 listStyle=\"inset-grouped\":\n";
    let slot = "      children\n";
    let window = "list height=90 listStyle=\"none\" virtualized=true estimated-item-height=40:\n";
    let section =
        "          for n in range(9) key=n:\n            section:\n              text `${n}`\n";
    let delete = "          for n in range(9) key=n:\n            row delete=drop(n):\n              text `${n}`\n";
    let sections = grouped.replace(":\n", " virtualized=true estimated-item-height=40:\n");
    let follow = sections.replace(":\n", " scrollFollowEnd=true:\n");
    let switched = format!(
        "column:\n      if name == \"a\":\n        {follow}          children\n      else:\n        {sections}          children\n"
    );
    for (list, body, children, routed, shared) in [
        (grouped, texts, "", false, [2, 2]),
        (grouped, texts, "", true, [2, 0]),
        (grouped, rich, "", false, [2, 0]),
        (grouped, rich, "", true, [2, 2]),
        (
            grouped,
            slot,
            "          section:\n            text \"x\"\n",
            true,
            [2, 2],
        ),
        (&sections, slot, section, false, [2, 2]),
        (&switched, "", section, true, [2, 2]),
        (window, slot, delete, false, [2, 0]),
    ] {
        let call = match children {
            "" => "        Box(name=\"a\")\n        Box(name=\"b\")\n".to_owned(),
            _ => {
                format!("        Box(name=\"a\"):\n{children}        Box(name=\"b\"):\n{children}")
            }
        };
        let (routes, key) = match routed {
            true => (
                "routes nav:\n  home \"/\"\n",
                " navigationKey=`${top(nav).id}`",
            ),
            false => ("", ""),
        };
        let declared = if children.is_empty() { "" } else { "  slot\n" };
        let source = format!(
            "{routes}component App:\n  state log = 0\n  action drop(n: number):\n    log = n\n  view:\n    column{key}:\n      column:\n{call}component Box(name: string):\n{declared}  view:\n    {list}{body}"
        );
        assert_eq!(shared_boxes(&source), shared, "{source}");
    }
}
