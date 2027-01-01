use crate::inline::{expand_checked, expand_checked_selective, Expanded};
use crate::{Node, Span, SyntaxError, VisitSpans};
use std::collections::BTreeSet;

const PARTS: &str = "
component Panel(title: string, pick: action)
  state open = false
  action flip
    open = !open
  view
    column
      text title
      Push(label=\"Pick\", go=pick)
      Push(label=\"More\", go=flip)
      if open
        Push(label=\"Close\", go=flip)
component Push(label: string, go: action)
  view
    Core(go=go)
      Picture(src=\"/a.png\")
      text label
component Core(go: action)
  slot
  state pressed = false
  action down
    pressed = true
  view
    button appearance=\"none\" press=go pointerdown=down
      Effect(on=pressed)
      children
component Effect(on: bool)
  view
    column opacity=(on ? 0.2 : 0)
component Picture(src: string)
  state loaded = false
  action shown
    loaded = true
  view
    column
      image src alt=\"\" load=shown
      if !loaded
        column width=4
";

/// A page of `panels` panels with titles of their own, after enough text that calls are shared.
fn page(panels: usize) -> String {
    let mut page = String::from(
        "component App\n  state tab = 0\n  action choose(at: number)\n    tab = at\n  view\n    column\n",
    );
    for _ in 0..super::super::ahead::LOOK_AHEAD {
        page += "      text \"\"\n";
    }
    for at in 0..panels {
        page += &format!("      Panel(title=\"{at}\", pick=choose({at}))\n");
    }
    page + PARTS
}

fn expand(source: &str) -> [(Expanded, Vec<SyntaxError>); 2] {
    let file = crate::parse(source).unwrap_or_else(|e| panic!("{e}"));
    let shared = expand_checked_selective(&file, true, &BTreeSet::new(), true);
    [expand_checked(&file, false), shared]
}

/// The nodes as written, without where, and without the numbers that tell instances apart.
fn written(expanded: &Expanded) -> String {
    let mut view = expanded.root.view.clone();
    view.visit_spans(&mut |span| *span = Span::default());
    let mut text = format!("{view:?}");
    for number in ["#", "instance: ", "tag: "] {
        let mut parts = text.split(number);
        let first = parts.next().unwrap().to_owned();
        text = parts.fold(first, |text, part| {
            text + number + part.trim_start_matches(|c: char| c.is_ascii_digit())
        });
    }
    text
}

fn held(expanded: &Expanded) -> usize {
    Node::walk_once(&expanded.root.view).count()
}

/// The nodes that the calls of every further panel add.
#[test]
fn equal_calls_hold_the_same_nodes() {
    let added = |which: usize| {
        let [few, many] = [4, 12].map(|panels| held(&expand(&page(panels))[which].0));
        (many - few) / 8
    };
    assert_eq!(added(0), 24);
    // The panel's own three, the button and label that take its argument, and the first node of
    // each of four shared calls.
    assert_eq!(added(1), 9);
}

#[test]
fn a_shared_call_reads_as_its_own_copy_does() {
    let [(copies, before), (shared, after)] = expand(&page(6));
    assert!(
        before.is_empty() && after.is_empty(),
        "{before:?} {after:?}"
    );
    assert!(shared.repeats && !copies.repeats);
    assert!(written(&copies) == written(&shared));
    assert_eq!(copies.instances, shared.instances);
    for (all, kept) in [
        (&copies.state_instances, &shared.state_instances),
        (&copies.action_instances, &shared.action_instances),
    ] {
        assert!(kept.len() < all.len());
        assert_eq!(shared.declarations(kept), all.len());
    }
    // Every declaration that a place reads is there.
    let states: BTreeSet<_> = shared.root.states.iter().map(|s| &*s.name).collect();
    for e in Node::walk(&shared.root.view).flat_map(Node::exprs) {
        for e in e.walk() {
            if let crate::Expr::Ident(name, _) = e {
                assert!(!name.contains('#') || states.contains(&**name), "{name}");
            }
        }
    }
}

/// Each page has two calls of one component that a check can tell apart.
#[test]
fn calls_that_a_check_can_tell_apart_are_expanded() {
    let text = "      text \"\"\n".repeat(super::super::ahead::LOOK_AHEAD);
    for (view, parts) in [
        // The rows of two lists have the same name for what they bind.
        (
            "for row in [1] key=row\n        Show(of=row)\n      for row in [2] key=row\n        Show(of=row)",
            "component Show(of: number)\n  view\n    text `${of}`\n",
        ),
        // One of the calls has another provider.
        (
            "With(ink=\"red\")\n      With(ink=\"blue\")",
            "component With(ink: string)\n  provide\n    tone = ink\n  view\n    Show()\n\
             component Show\n  inject\n    tone: string\n  view\n    text tone\n",
        ),
        // Each has a request, and each can have a task.
        (
            "Twice()",
            "type Page = { name: string }\ncomponent Twice\n  view\n    column\n      Show()\n\
             component Show\n  resource page = load() as shape Page\n  view\n    text page.name\n",
        ),
        // Equal values, but only the first is the name of a request, so the second is refused.
        (
            "Both(page=page)",
            "component Both(page: string)\n  derive copy = page\n  view\n    column\n\
             \x20     Show(page=page)\n      Show(page=copy)\n\
             component Show(page: string)\n  view\n    Wait(page=page)\n\
             component Wait(page: string)\n  view\n    text `${pending(page)}`\n",
        ),
        // A report reads the argument where its component stands.
        (
            "Show(n=1)\n      Show(n=2)",
            "component Show(n: number)\n  report:\n    busy = n > 1\n  view\n    text \"a\"\n",
        ),
        // A check pairs an ID with the instance that has it.
        (
            "Show()\n      Show()",
            "component Show\n  view\n    column id=\"a\"\n",
        ),
        // Another check reads which components are around a button without an `appearance`.
        (
            "Show()\n      Show()",
            "component Show\n  view\n    button\n      text \"a\"\n",
        ),
        // The same text is a heading in the header of a section and not elsewhere.
        (
            "Show()\n      Show()",
            "component Show\n  view\n    row\n      text \"a\" aria-level=3\n",
        ),
    ] {
        let source = format!(
            "component App\n  resource page = load() as shape string\n  view\n    column\n\
             {text}      {view}\n{parts}"
        );
        let [(copies, before), (shared, after)] = expand(&source);
        assert_eq!(before, after, "{view}");
        assert_eq!(held(&copies), held(&shared), "{view}");
        assert!(!shared.repeats, "{view}");
    }
}

const BARS: &str = "
component Bar(title: string, pick: action)
  state open = false
  action flip
    open = !open
  view
    column
      Tap(title=title, go=pick)
        row
          Picture(src=\"/a.png\")
          text \"Pick\"
      Tap(title=\"More\", go=flip)
        row
          Picture(src=\"/b.png\")
          text (open ? \"Less\" : \"More\")
      Tap(title=\"Name\", go=flip)
        row
          Picture(src=\"/c.png\")
          text title
component Tap(title: string, go: action)
  slot
  view
    TapCore(title=title, go=go)
      children
component TapCore(title: string, go: action)
  slot
  resource page = exactPage() as shape Page
  state pressed = false
  action down
    pressed = true
  view
    button appearance=\"none\" press=go pointerdown=down aria-label=title
      Effect(on=pressed)
      column
        text page.platform
        children
";

/// [`page`] with calls that pass `children` on, and a fact of the device in the innermost one.
fn bars(bars: usize) -> String {
    let page = page(0).replace(
        "component App",
        "type Page = { platform: string }\ncomponent App",
    );
    let calls = (0..bars).map(|at| format!("      Bar(title=\"{at}\", pick=choose({at}))\n"));
    page.replace(PARTS, &(calls.collect::<String>() + BARS + PARTS))
}

/// A call holds the nodes of an equal one with what it writes under it. Where only the component
/// around them differs, the slot still holds the same nodes.
#[test]
fn equal_children_hold_the_same_nodes() {
    let added = |which: usize| {
        let [few, many] = [4, 12].map(|count| held(&expand(&bars(count))[which].0));
        (many - few) / 8
    };
    assert_eq!(added(0), 31);
    // The bar's column. The first call has its button, effect, column, text and the row that it
    // writes, which holds the nodes below it. The second call is one node. The third writes the
    // bar's title, so only its effect and picture hold others.
    assert_eq!(added(1), 1 + 5 + 1 + 7);
}

/// Each instance has its own entry and number, also where another one wrote its children.
#[test]
fn shared_children_read_as_their_own_copies_do() {
    let [(copies, before), (shared, after)] = expand(&bars(6));
    assert!(before.is_empty() && after.is_empty(), "{after:?}");
    assert!(shared.repeats);
    assert!(written(&copies) == written(&shared));
    assert_eq!(copies.instances, shared.instances);
    assert_eq!(copies.use_parents, shared.use_parents);
    assert_eq!(
        shared.declarations(&shared.state_instances),
        copies.state_instances.len()
    );
}

/// What the compiler learns of a node belongs to its place in the source, and some checks read
/// which component wrote the nodes around an element.
#[test]
fn children_that_a_check_can_tell_apart_are_expanded() {
    let text = "      text \"\"\n".repeat(super::super::ahead::LOOK_AHEAD);
    let two = "Use(of=\"a\")\n      Use(of=\"b\")";
    let twice = "Box()\n        row\n          text \"a\"";
    for (calls, children, shares) in [
        (two, "row\n          text \"a\"", true),
        (&*format!("{twice}\n      {twice}"), "", false),
        (two, "row\n          text of", false),
        (two, "row id=\"a\"\n          text \"a\"", false),
        (two, "button\n          text \"a\"", false),
        (two, "row\n          text \"a\" aria-level=3", false),
        (two, "Ask()", false),
        // The warning about this image names the calls that include it.
        (two, "row\n          image \"/a.png\"", false),
    ] {
        let source = format!(
            "component App\n  view\n    column\n{text}      {calls}\n\
             component Use(of: string)\n  view\n    column aria-label=of\n      Box()\n        {children}\n\
             component Box\n  slot\n  view\n    column\n      children\n\
             component Ask\n  resource word = load() as shape string\n  view\n    text word\n"
        );
        let [(copies, before), (shared, after)] = expand(&source);
        assert_eq!(before, after, "{children}");
        let fewer = held(&shared) < held(&copies);
        assert_eq!(fewer, shares, "{calls}: {children}");
    }
}

/// Only the calls that differ at a span are expanded apart there.
#[test]
fn calls_are_apart_at_a_span_only() {
    let mut file = crate::parse(&page(6)).unwrap();
    let none = BTreeSet::new();
    let nodes = |file: &_| held(&expand_checked_selective(file, true, &none, true).0);
    let all = nodes(&file);
    let (shared, _) = expand_checked_selective(&file, true, &none, true);
    let spans: BTreeSet<_> = shared.shared_calls().spans.keys().copied().collect();
    let Some(first) = spans.first() else {
        panic!("equal calls are at several places")
    };
    let at = shared.shared_calls().alike(BTreeSet::from([*first]));
    super::keep_calls_apart(&mut file, at.clone());
    let apart = nodes(&file);
    let (again, _) = expand_checked_selective(&file, true, &none, true);
    assert!(at
        .iter()
        .all(|&span| again.shared_calls().standing(span, "").next().is_none()));
    super::keep_calls_apart(&mut file, at);
    assert!(all < apart && apart < nodes(&file), "{all} {apart}");
}

/// A smaller page holds each call apart, so lowering reads what the checks did.
#[test]
fn a_small_page_shares_no_call() {
    let source = page(6).replace("      text \"\"\n", "");
    let [(copies, _), (shared, _)] = expand(&source);
    assert!(!shared.repeats);
    assert_eq!(copies.root.view, shared.root.view);
}

/// No node after the last call would notice that it crosses the limit.
#[test]
fn the_sites_of_a_repeated_call_count_against_a_budget() {
    let mut page = String::from("component App\n  view\n    column\n");
    page += &"      text \"\"\n".repeat(super::super::ahead::LOOK_AHEAD);
    page += "      Pair()\n      Pair()\ncomponent Pair\n  view\n    column\n      text \"ok\"\n";
    let sites = 1 + super::super::ahead::LOOK_AHEAD + 4;
    for limit in [sites, sites - 1] {
        let mut file = crate::parse(&page).unwrap();
        crate::budget::Budget::attach(&mut file, Some(limit), None, |_| None);
        let (expanded, _) = expand_checked_selective(&file, false, &BTreeSet::new(), true);
        assert!(expanded.repeats);
        let observed = file.excess().map(|e| (e.observed, e.components.clone()));
        let refused = (limit < sites).then(|| (sites as u64, vec![("Pair".into(), 2)]));
        assert_eq!(observed, refused);
    }
}
