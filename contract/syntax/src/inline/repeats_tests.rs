use super::{
    expand_checked, expand_checked_selective, expand_selective_sites_with_guards,
    CallChainInterner, Expanded,
};
use crate::SyntaxError;
use std::collections::{BTreeMap, BTreeSet};

const WRAPS: &str = "
type Page = { name: string }
component Two(a: bool)
  slot
  view
    if a
      row
        children
    else
      column
        children
component Mixed(rows: string[])
  slot
  view
    column
      children
      for row in rows key=row
        children
component Twice
  slot
  view
    column
      children
      children
component Lists(a: bool)
  slot
  view
    if a
      for row in [1, 2] key=row
        children
    else
      for row in [3] key=row
        children
component Three(n: number)
  slot
  state open = true
  view
    if n == 1
      row
        children
    elif open
      column
        children
component Calls(name: string)
  slot
  view
    if name.startsWith(\"a\")
      row
        children
    else
      column
        children
component Count
  state n = 0
  action add
    n = n + 1
  view
    button press=add
      text `${n}`
component Ask
  resource page = load() as shape Page
  view
    text page.name
component Work
  state n = 0
  action add
    n = n + 1
  task count mount
    every(1000, add)
  view
    text `${n}`
component Save
  mutation saved as shape Page
  action go
    send saved = save()
  view
    button press=go
      text \"Save\"
component Edit
  derive target = localId(\"name\")
  action go
    focus(target)
  view
    column
      button press=go
        text \"Edit\"
      input id=target
";

fn page(view: &str) -> String {
    format!("component App\n  state wide = true\n  view\n    column\n{view}{WRAPS}")
}

fn expand(source: &str) -> [(Expanded, Vec<SyntaxError>); 2] {
    let file = crate::parse(source).unwrap();
    let shared = expand_checked_selective(&file, true, &BTreeSet::new(), true);
    [expand_checked(&file, false), shared]
}

/// The nodes as written, without the numbers that tell expansions apart.
fn written(expanded: &Expanded) -> String {
    let mut text = format!("{:?}", expanded.root.view);
    for number in ["#", "instance: ", "tag: ", ":s"] {
        let mut parts = text.split(number);
        let first = parts.next().unwrap().to_owned();
        text = parts.fold(first, |text, part| {
            text + number + part.trim_start_matches(|c: char| c.is_ascii_digit())
        });
    }
    text
}

#[test]
fn places_that_repeat_a_fill_read_the_same_nodes() {
    for (view, held) in [
        ("      Two(a=wide)\n        Count()\n", 3),
        (
            "      Two(a=wide)\n        Two(a=!wide)\n          Two(a=wide)\n            Count()\n",
            5,
        ),
        // The second call has a fill of its own.
        (
            "      Two(a=wide)\n        Count()\n      Two(a=wide)\n        Count()\n",
            5,
        ),
    ] {
        let source = page(view);
        let [(copies, errors), (shared, none)] = expand(&source);
        assert!(errors.is_empty() && none.is_empty(), "{errors:?} {none:?}");
        assert_eq!(written(&copies), written(&shared), "{view}");
        assert!(shared.repeats && !copies.repeats, "{view}");
        assert_eq!(shared.instances.len(), held, "{view}");
        let places: usize = (0..held).map(|at| shared.times(at)).sum();
        assert_eq!(places, copies.instances.len(), "{view}");
    }
}

/// `Both` draws its fill inside the fills of two `Two`s. The draw in the second holds the nodes
/// of the one in the first, so a repeat of the second stands for instances older than itself.
#[test]
fn a_repeat_counts_the_instances_of_an_earlier_draw() {
    let both = "component Both(b: bool)
  slot
  view
    if b
      Two(a=b)
        children
    else
      Two(a=b)
        children
";
    let source = page("      Both(b=wide)\n        Count()\n") + both;
    let [(copies, _), (shared, _)] = expand(&source);
    assert!(shared.repeats);
    let uses = |ex: &Expanded, name: &str| -> usize {
        let instances = ex.instances.iter().enumerate();
        let named = instances.filter(|(_, i)| i.component == name);
        named.map(|(at, _)| ex.times(at)).sum()
    };
    for (name, count) in [("Both", 1), ("Two", 2), ("Count", 4)] {
        assert_eq!(uses(&copies, name), count, "{name}");
        assert_eq!(uses(&shared, name), count, "{name}");
    }
    let counts = shared.instances.iter().filter(|i| i.component == "Count");
    assert_eq!(counts.count(), 1);
}

#[test]
fn a_place_that_differs_for_the_fill_expands_it() {
    for view in [
        "      Mixed(rows=[\"a\"])\n        Count()\n",
        "      Twice()\n        Count()\n",
        "      Lists(a=true)\n        Count()\n",
        // The gate of the second request or task would read more, or call something.
        "      Three(n=1)\n        Ask()\n",
        "      Three(n=1)\n        Work()\n",
        "      Calls(name=\"a\")\n        Ask()\n",
    ] {
        let [(copies, before), (shared, after)] = expand(&page(view));
        assert_eq!(before, after, "{view}");
        assert!(!shared.repeats, "{view}");
        assert_eq!(copies.root.view, shared.root.view, "{view}");
        assert_eq!(copies.instances.len(), shared.instances.len(), "{view}");
    }
}

/// The checks read one request, mutation, task or ID for both arms. Lowering gives each its own.
#[test]
fn places_that_repeat_a_fill_share_its_work() {
    let work = |ex: &Expanded| {
        let root = &ex.root;
        root.resources.len() + root.mutations.len() + root.tasks.len()
    };
    for (child, works) in [("Ask", 1), ("Save", 1), ("Work", 1), ("Edit", 0)] {
        for nested in [false, true] {
            let view = if nested {
                format!("      Two(a=wide)\n        Two(a=!wide)\n          {child}()\n")
            } else {
                format!("      Two(a=wide)\n        {child}()\n")
            };
            let source = page(&view);
            let [(copies, errors), (shared, none)] = expand(&source);
            assert!(errors.is_empty() && none.is_empty(), "{errors:?} {none:?}");
            assert_eq!(written(&copies), written(&shared), "{view}");
            let places = if nested { 4 } else { 2 };
            assert_eq!((work(&copies), work(&shared)), (works * places, works));
            assert!(shared.shared_calls().works(), "{view}");

            // A finding about one of them needs each.
            let mut file = crate::parse(&source).unwrap();
            let at = shared.shared_calls().apart(std::iter::empty(), true);
            super::keep_calls_apart(&mut file, at);
            let (apart, _) = expand_checked_selective(&file, true, &BTreeSet::new(), true);
            assert!(!apart.shared_calls().works(), "{view}");
            assert_eq!(apart.root.view, copies.root.view, "{view}");

            // A selection and a source search pair each place with its own work.
            let (sources, _) = super::expand_hygienic(
                &file,
                (false, super::Expansion::Full(super::Places::Sources)),
            );
            assert_eq!(work(&sources), works * places, "{view}");
        }
    }
}

#[test]
fn a_warning_on_an_argument_of_shared_work_separates_its_places() {
    let source = page("      Two(a=wide)\n        Load(id=42)\n        Work()\n")
        + r#"component Load(id: number)
  resource item = load(id) as shape Page
  mutation sent as shape Page
  action save
    send sent = save(Page(name="title"))
  view
    button press=save
      text item.name
"#;
    let file = crate::parse(&source).unwrap();
    let (shared, errors) = expand_checked_selective(&file, true, &BTreeSet::new(), true);
    assert!(errors.is_empty(), "{errors:?}");
    let root = &shared.root;
    let written = file.components.last().unwrap();
    let field = root.actions[0]
        .exprs()
        .flat_map(crate::Expr::walk)
        .find(|e| matches!(e, crate::Expr::NamedArg(..)))
        .unwrap();
    // Launch identity names the written argument. A stale answer names the substituted read.
    for span in [
        written.resources[0].args[0].span(),
        root.resources[0].args[0].span(),
        field.span(),
        root.tasks[0].timer.0.span(),
    ] {
        let at = shared.shared_calls().apart([(span, "")].into_iter(), false);
        assert!(!at.is_empty(), "{span:?}");
        let mut file = file.clone();
        super::keep_calls_apart(&mut file, at);
        let (apart, _) = expand_checked_selective(&file, true, &BTreeSet::new(), true);
        assert_eq!(apart.root.resources.len(), 2, "{span:?}");
    }
}

/// Nested calls double the copies. The refusal comes at the same place with the same words.
#[test]
fn a_repeated_fill_counts_toward_the_copy_limit() {
    for (depth, refused) in [(12, false), (13, true)] {
        let mut view = String::new();
        for level in 0..depth {
            view += &format!("{}Two(a=wide)\n", "  ".repeat(3 + level));
        }
        view += &format!("{}Count()\n", "  ".repeat(3 + depth));
        let [(_, before), (_, after)] = expand(&page(&view));
        assert_eq!(before, after, "{depth}");
        assert_eq!(!before.is_empty(), refused, "{depth}: {before:?}");
    }
}

/// Admission reads where each retained call stands. A shared body draws a fill at several places
/// like the page does.
#[test]
fn places_that_repeat_a_fill_retain_the_same_calls() {
    let view = "      Two(a=wide)
        Two(a=!wide)
          Leaf(n=1)
          Leaf(n=2)
      Shell()
";
    let source = page(view)
        + "component Leaf(n: number)
  view
    text `${n}`
component Shell
  state wide = false
  view
    column
      Two(a=wide)
        Leaf(n=3)
";
    let file = crate::parse(&source).unwrap();
    let (checked, _) = expand_checked(&file, false);
    let compiled = BTreeSet::from(["Leaf".to_owned(), "Shell".to_owned()]);
    let none = BTreeMap::new();
    let select = |repeats| {
        let (root, called, errors) = expand_selective_sites_with_guards(
            &file, &compiled, None, true, &checked, &none, repeats,
        );
        assert!(errors.is_empty(), "{errors:?}");
        let mut chains = CallChainInterner::new();
        let mut calls = |parents: &[u32], instances: &[_]| -> Vec<_> {
            (parents.iter())
                .map(|&parent| chains.intern_instance(instances, parent))
                .collect()
        };
        let page = calls(&root.use_parents, &root.instances);
        let body = calls(
            &root.body_use_parents["Shell"],
            &root.body_instances["Shell"],
        );
        let shell = called.iter().find(|c| c.name == "Shell").unwrap();
        let body_view = Expanded {
            root: shell.clone(),
            ..Expanded::default()
        };
        let views = [written(&root), written(&body_view)];
        (views, page, body, root.repeats, root.instances.len())
    };
    let (views, page, body, repeats, held) = select(true);
    let (own_views, own_page, own_body, own_repeats, own_held) = select(false);
    assert!(repeats && !own_repeats && held < own_held);
    assert_eq!(views, own_views);
    assert_eq!((page.len(), body.len()), (9, 2));
    assert_eq!((page, body), (own_page, own_body));
}

#[test]
fn only_a_large_page_leaves_its_thunks_out_of_the_checks() {
    for (calls, out) in [(2_000, false), (4_200, true)] {
        let view = "      Label(n=1 + 1)\n".repeat(calls);
        let source = page(&view) + "component Label(n: number)\n  view\n    text `${n}`\n";
        let [(own, _), (checked, _)] = expand(&source);
        assert_eq!(own.thunks.len(), calls);
        assert!(!own.for_checks());
        assert_eq!(checked.for_checks(), out);
        assert_eq!(checked.thunks.len(), if out { 0 } else { calls });
        assert_eq!(own.root.view, checked.root.view);
    }
}

/// Changing which calls share a body leaves their siblings' source spans, owners and values
/// alone. A selection reads those siblings from the checked view, even on a later pass.
#[test]
fn selections_read_unchanged_children_from_the_checked_view() {
    use crate::Node;
    let file = crate::parse(
        r#"routes nav:
  tab home "/" Home
component App:
  view:
    main:
      outlet
component Home:
  view:
    column:
      Card(label="First")
      Badge()
      Card(label="Last")
      Badge()
component Card(label: string):
  view:
    column role="group" aria-label=label:
      row:
        text label
        text "Details"
component Badge:
  view:
    column:
      text "Badge"
"#,
    )
    .unwrap();
    let (checked, errors) = expand_checked(&file, true);
    assert!(errors.is_empty(), "{errors:?}");
    let cards = |ex: &Expanded| {
        Node::walk(&ex.root.view)
            .filter_map(|node| match node {
                Node::Element { tag, children, .. } if tag == "row" => Some(children.as_ptr()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let original = cards(&checked);
    assert_eq!(original.len(), 2);
    let keep = BTreeSet::from(["Badge".to_owned()]);
    let first = checked
        .instances
        .iter()
        .find(|i| i.component == "Badge")
        .unwrap()
        .call;
    let mut empty = checked.clone();
    empty.root.view.clear();
    for limit in [2, 1] {
        let filter =
            |_: &str, span: crate::Span, _: bool, _: &[super::Instance], _: Option<u32>| {
                limit == 2 || span == first
            };
        let select = |ex| super::expand_selective_sites(&file, &keep, Some(&filter), true, ex);
        let (ex, bodies, errors) = select(&checked);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(ex.use_parents.len(), limit);
        assert_eq!(cards(&ex), original);
        assert_eq!(select(&empty), (ex, bodies, errors));
    }
}

#[test]
fn selection_keeps_the_sign_of_zero() {
    use crate::{Expr, Node, Nodes};
    let file = crate::parse("component App\n  view\n    row\n      text 0\n").unwrap();
    let (mut checked, errors) = expand_checked(&file, true);
    assert!(errors.is_empty(), "{errors:?}");
    Nodes::change_once(&mut checked.root.view, &mut |node| {
        if let Node::Element { positional, .. } = node {
            if let [Expr::Number(n, _)] = positional.as_mut_slice() {
                *n = -0.0;
            }
        }
    });
    let sign = |ex: &Expanded| {
        Node::walk(&ex.root.view)
            .flat_map(Node::exprs)
            .find_map(|e| match e {
                Expr::Number(n, _) => Some(n.is_sign_negative()),
                _ => None,
            })
    };
    assert_eq!(sign(&checked), Some(true));
    let (ex, _, errors) =
        super::expand_selective_sites(&file, &BTreeSet::new(), None, true, &checked);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(sign(&ex), Some(false));
}

#[test]
fn a_forwarded_literal_picks_the_control_before_drawing_its_children() {
    for (ty, yes, no, cond) in [
        ("bool", "true", "false", "value"),
        ("number", "0", "1", "value == 0"),
        ("number?", "some(-1)", "none", "value != none"),
        ("string?", "some(\"/help\")", "none", "value != none"),
        ("string?", "none", "some(\"/help\")", "none == value"),
    ] {
        let source = format!(
            r#"component App:
  view:
    column:
      Pass(value={yes}):
        text "first"
      Pass(value={no}):
        text "second"
component Pass(value: {ty}):
  slot
  view:
    Control(value=value):
      children
component Control(value: {ty}):
  slot
  view:
    if {cond}:
      link href="/help":
        children
    else:
      button:
        children
"#
        );
        for (view, errors) in expand(&source) {
            assert!(errors.is_empty(), "{errors:?}");
            let tags: Vec<_> = crate::Node::walk(&view.root.view)
                .map(|node| match node {
                    crate::Node::Element { tag, .. } => tag.as_str(),
                    _ => "region",
                })
                .collect();
            assert_eq!(tags, ["column", "link", "text", "button", "text"], "{cond}");
        }
    }
}

/// A region below an element must not keep the lists above it apart: an app with a condition in
/// each of its cards would hold its whole view twice while the compiler chooses shared bodies.
#[test]
fn a_selection_reads_every_kind_of_region_from_the_checked_view() {
    use crate::Node;
    for region in [
        "if on:\n          text label\n        else:\n          text \"off\"",
        "if on:\n          if label == \"a\":\n            text label",
        "for n in rows key=n:\n          text n",
        "match pick:\n          case some(n):\n            text n\n          case none:\n            text \"none\"",
        "match mark:\n          case New:\n            text label\n          case Old:\n            text \"old\"",
        "@header:\n          text label",
        "column role=\"tabpanel\":\n          text label",
        "with style(color=\"red\"):\n          text label",
        "let twice = label + label\n        text twice",
        "Frame():\n          if on:\n            text label",
    ] {
        let source = format!(
            r#"enum Mark = New | Old
component App:
  view:
    column navigationKey="tabs":
      Card(label="a")
      Badge()
component Card(label: string):
  state on = false
  state rows = ["x"]
  state mark = Mark.New
  state pick: string? = none
  view:
    column role="group":
      row:
        {region}
component Frame:
  slot
  view:
    column:
      children
component Badge:
  view:
    text "Badge"
"#
        );
        let file = crate::parse(&source).unwrap_or_else(|e| panic!("{region}: {e:?}"));
        let (checked, errors) = expand_checked(&file, true);
        assert!(errors.is_empty(), "{region}: {errors:?}");
        let keep = BTreeSet::from(["Badge".to_owned()]);
        let select = |ex| super::expand_selective_sites(&file, &keep, None, true, ex);
        let selected = select(&checked);
        let group = |ex: &Expanded| {
            let found = Node::walk(&ex.root.view).find_map(|node| match node {
                Node::Element { attrs, children, .. } if attrs.iter().any(|a| a.name == "role") => {
                    Some(children.as_ptr())
                }
                _ => None,
            });
            found.expect("the card")
        };
        assert_eq!(group(&selected.0), group(&checked), "{region}");
        let mut empty = checked.clone();
        empty.root.view.clear();
        assert_eq!(select(&empty), selected, "{region}");
    }
}

#[test]
fn a_selection_reuses_the_fill_of_a_retained_call() {
    let source = r#"component App:
  view:
    column:
      Frame():
        text "First"
      Frame():
        text "Second"
component Frame:
  slot
  view:
    row:
      children
"#;
    let file = crate::parse(source).unwrap();
    let keep = BTreeSet::from(["Frame".to_owned()]);
    let (checked, errors) = expand_checked_selective(&file, true, &keep, true);
    assert!(errors.is_empty(), "{errors:?}");
    let (selected, _, errors) = super::expand_selective_sites(&file, &keep, None, true, &checked);
    assert!(errors.is_empty(), "{errors:?}");
    // The first call also shows the body for the checks. Only the second fill agrees.
    let second = |ex: &Expanded| {
        let crate::Node::Use { children, .. } = ex.root.view[0].children().nth(1).unwrap() else {
            panic!("expected a retained Frame");
        };
        assert_eq!(children.len(), 1);
        children.as_ptr()
    };
    assert_eq!(second(&checked), second(&selected));
}

/// Three reads in each of two calls should still hold just one copy of each part.
#[test]
fn every_read_of_an_argument_shares_the_parts_of_its_choice() {
    use crate::{Expr, Node};
    for tone in [
        r#"step == 0 ? "new" : step == 1 ? "open" : "done""#,
        r#"label ?? "new""#,
    ] {
        let source = format!(
            r#"component App:
  state step = 0
  state label: string? = none
  view:
    column:
      Outer(tone=({tone}))
component Outer(tone: string):
  view:
    column:
      Inner(tone=tone)
      Inner(tone=tone)
component Inner(tone: string):
  view:
    column padding=(tone == "open" ? 8 : 12) gap=(tone == "done" ? 0 : 4):
      text tone
"#
        );
        for (view, errors) in expand(&source) {
            assert!(errors.is_empty(), "{errors:?}");
            let reads: Vec<_> = Node::walk(&view.root.view)
                .flat_map(Node::exprs)
                .flat_map(Expr::walk)
                .filter_map(|e| match e {
                    Expr::Ternary(a, b, c, _) if matches!(b.as_ref(), Expr::Str(word, _) if word == "new") => {
                        Some([a, b, c])
                    }
                    Expr::Match {
                        subject, some, none, ..
                    } => Some([subject, some, none]),
                    _ => None,
                })
                .map(|parts| parts.map(|part| std::ptr::from_ref(part.as_ref())))
                .collect();
            assert_eq!(reads.len(), 6, "{tone}");
            assert_eq!(BTreeSet::from_iter(reads).len(), 1, "{tone}");
        }
    }
}

#[test]
fn a_settled_wrapper_keeps_the_owner_but_only_one_copy_of_state() {
    for (view, errors) in expand(&page("      Two(a=false)\n        Count()\n")) {
        assert!(errors.is_empty(), "{errors:?}");
        let [crate::Node::Element { children, .. }] = &view.root.view[..] else {
            panic!("missing column");
        };
        let [crate::Node::When {
            then, otherwise, ..
        }] = children.as_slice()
        else {
            panic!("the arm owns the state");
        };
        assert!(then.is_empty() && otherwise.len() == 1);
        assert_eq!(view.instances.len(), 3);
    }
}

#[test]
fn a_fill_in_a_box_and_a_description_list_checks_the_second_parent() {
    let source = page("      Pair(a=wide)\n        Two(a=true)\n          text \"item\"\n")
        + "component Pair(a: bool)
  slot
  view
    if a
      row
        children
    else
      dl
        children
";
    for (view, errors) in expand(&source) {
        assert!(errors.is_empty(), "{errors:?}");
        let conditions = crate::Node::walk(&view.root.view)
            .filter(|n| matches!(n, crate::Node::When { .. }))
            .count();
        assert_eq!(conditions, 2);
    }
}

/// The arms of an `elif` nest. In a row, the region that separates two places owns what the fill
/// declares, also if the first place is deeper. It is around both and tells their rows apart.
#[test]
fn a_deeper_arm_reads_the_nodes_of_the_first() {
    let pick = "component Pick(n: number)
  slot
  view
    if n == 0
      row gap=1
        children
    elif n == 1
      column gap=1
        children
    else
      row gap=2
        children
component Deep(n: number)
  slot
  view
    if n < 2
      if n == 0
        row gap=1
          children
      else
        column gap=1
          children
    else
      row gap=2
        children
component Plain
  view
    text \"plain\"
";
    let alone = "      NAME(n=N)\n        ";
    let rows = "      for x in [1, 2] key=x\n        NAME(n=N)\n          ";
    for (view, name, held) in [
        (alone, "Pick", 1),
        (rows, "Pick", 1),
        (alone, "Deep", 1),
        (rows, "Deep", 1),
    ] {
        for n in ["1", "(wide ? 1 : 0)"] {
            for label in ["Plain", "Count"] {
                let view = view.replace("NAME", name).replace('N', n);
                let source = page(&format!("{view}{label}()\n")) + pick;
                let [(copies, errors), (shared, none)] = expand(&source);
                assert!(errors.is_empty() && none.is_empty(), "{errors:?} {none:?}");
                assert_eq!(written(&copies), written(&shared), "{source}");
                let labels = shared.instances.iter().enumerate();
                let labels: Vec<_> = labels.filter(|(_, i)| i.component == label).collect();
                assert_eq!(labels.len(), held, "{source}");
                let places: usize = labels.iter().map(|&(at, _)| shared.times(at)).sum();
                assert_eq!(places, 3, "{source}");
                if label == "Count" && view.starts_with("      for") {
                    let between = crate::Node::walk(&shared.root.view).find_map(|n| match n {
                        crate::Node::When { tag, .. } => Some(*tag),
                        _ => None,
                    });
                    let owning = shared.owning_regions();
                    assert!(owning.contains(&between.unwrap()), "{owning:?} {source}");
                }
            }
        }
    }
}

/// A box admits what a button refuses, so a wrapper in the children depends on which is around it.
/// Each kind has one draw, in whatever order the arms have them.
#[test]
fn only_children_with_a_wrapper_depend_on_the_element_around_them() {
    let card = "component Card(a: bool)
  slot
  view
    if a
      button
        children
    else
      row
        children
component Turns(a: bool)
  slot
  view
    if a
      if a
        button
          children
      else
        row
          children
    else
      if a
        button
          children
      else
        row
          children
component Plain
  view
    text \"plain\"
";
    for (call, label, held) in [
        ("Card", "Plain()\n", 1),
        ("Card", "Two(a=true)\n          Plain()\n", 2),
        ("Turns", "Two(a=true)\n          Plain()\n", 2),
    ] {
        let source = page(&format!("      {call}(a=wide)\n        {label}")) + card;
        let [(copies, errors), (shared, none)] = expand(&source);
        assert!(errors.is_empty() && none.is_empty(), "{errors:?} {none:?}");
        assert_eq!(written(&copies), written(&shared), "{source}");
        let labels = shared.instances.iter().filter(|i| i.component == "Plain");
        assert_eq!(labels.count(), held, "{source}");
    }
}

#[test]
fn a_draw_that_exceeds_the_depth_limit_leaves_the_first_owner_alone() {
    let mut view = String::from("      for x in [1, 2] key=x\n        Deep(a=wide)\n");
    // Five sites above the fill in the first arm and six in the second. Count adds two.
    for depth in 0..249 {
        view += &format!("{}row\n", "  ".repeat(5 + depth));
    }
    view += &format!("{}Count()\n", "  ".repeat(254));
    let source = page(&view)
        + "component Deep(a: bool)
  slot
  view
    if a
      if a
        row
          children
    else
      row
        row
          row
            children
";
    let [(copies, before), (shared, after)] = expand(&source);
    assert_eq!(before.len(), 1, "{before:?}");
    assert_eq!(before[0].id, "syntax-inline-depth");
    assert_eq!(after, before);
    assert_eq!(shared.owners, copies.owners);
    assert_eq!(shared.owning_regions(), copies.owning_regions());
}

/// The first place fits the view of `Plain` two sites longer than the last one does, which then
/// refuses it as it does with nodes of its own.
#[test]
fn a_deeper_arm_reads_only_nodes_that_fit_there() {
    let pick = "component Pick(n: number)
  slot
  view
    if n == 0
      row gap=1
        children
    elif n == 1
      row gap=2
        children
    elif n == 2
      row gap=3
        children
    else
      row gap=4
        children
component Plain
  view
    row
      text \"plain\"
";
    // A column, three conditions and a row stand around the last place.
    for (boxes, fits) in [(200, true), (249, true), (250, false), (251, false)] {
        for n in ["0", "(wide ? 1 : 0)"] {
            let mut view = format!("      Pick(n={n})\n");
            for depth in 0..boxes {
                view += &format!("{}row\n", "  ".repeat(4 + depth));
            }
            view += &format!("{}Plain()\n", "  ".repeat(4 + boxes));
            let [(copies, before), (shared, after)] = expand(&(page(&view) + pick));
            assert_eq!(before.is_empty(), fits, "{boxes} {n}: {before:?}");
            assert_eq!(after, before, "{boxes} {n}");
            assert_eq!(written(&copies), written(&shared), "{boxes} {n}");
            let plain = shared.instances.iter().filter(|i| i.component == "Plain");
            assert_eq!(plain.count(), 1, "{boxes} {n}");
        }
    }
}
