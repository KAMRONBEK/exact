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
