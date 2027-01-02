//! What the checks hold of a page whose components draw their content in several arms.

/// A form of `InnerForm` rows inside `depth` components that each draw `children` in two arms.
fn form(depth: usize) -> String {
    let mut source = "component App
  state mode = 0
  state last = \"\"
  action record(v: string)
    last = v
  view
    column
      text last
"
    .to_owned();
    for level in 0..depth {
        source += &format!("{}Wrap{level}(mode=mode)\n", "  ".repeat(3 + level));
    }
    source += &format!("{}InnerForm(onPick=record)\n", "  ".repeat(3 + depth));
    for level in 0..depth {
        source += &format!(
            "component Wrap{level}(mode: number)
  slot
  view
    if mode == 0
      column padding=4
        children
    else
      column padding=5
        children
"
        );
    }
    source += "component InnerForm(onPick: action(string))
  state picked = \"\"
  action choose(v: string)
    picked = v
    onPick(v)
  view
    column
      text picked
      for row in [\"a\", \"b\", \"c\"] key=row
        Card(variant=row)
          button press=choose(row)
            text row
component Card(variant: string)
  slot
  view
    if variant == \"a\"
      column padding=6
        children
    else
      column padding=7
        children
";
    source
}

/// The held nodes grow with the text of the page, and not with its number of paths.
#[test]
fn the_checks_hold_a_repeated_fill_once() {
    let nodes = |depth| {
        let file = contract_syntax::parse(&form(depth)).unwrap();
        let checked = super::check_all_with_holes(&file, false, |_| false, None)
            .0
            .unwrap();
        let [(name, nodes), ..] = checked.expanded.counts();
        assert_eq!(name, "nodes");
        nodes
    };
    let [four, eight, ten] = [4, 8, 10].map(nodes);
    assert_eq!(eight - four, 2 * (ten - eight), "{four} {eight} {ten}");
    assert!(ten < 100, "{four} {eight} {ten}");
}

fn check_again(checked: &super::Checked<'_>) -> super::Sink {
    let mut sink = super::Sink::default();
    let expansion =
        super::component::Expansion::checked(&checked.expanded, checked.file, &checked.types);
    super::component::check_component_expanded(
        &checked.expanded.root,
        &checked.types,
        &expansion,
        &[],
        &mut sink,
    );
    sink
}

#[test]
fn the_view_check_reads_a_shared_list_once() {
    let file = contract_syntax::parse(&form(6)).unwrap();
    let checked = super::check_all_with_holes(&file, false, |_| false, None)
        .0
        .unwrap();
    assert!(checked.expanded.repeats);
    let sink = check_again(&checked);
    assert!(sink.errors.is_empty(), "{:?}", sink.errors);
    assert_eq!(sink.view_nodes, checked.expanded.counts()[0].1);
}

#[test]
fn the_view_check_reads_a_shared_list_again_under_a_different_binding() {
    use contract_syntax::Node;
    let file = contract_syntax::parse(
        r#"component App
  view
    column
      for x in [true] key=x
        if x
          text "yes"
      for x in ["no"] key=x
        text x
"#,
    )
    .unwrap();
    let mut checked = super::check(&file, |_| false).unwrap();
    let [Node::Element { children, .. }] = checked.expanded.root.view.as_mut_slice() else {
        unreachable!()
    };
    let [Node::Each { body: first, .. }, Node::Each { body: second, .. }] = children.as_mut_slice()
    else {
        unreachable!()
    };
    second.clone_from(first);
    checked.expanded.repeats = true;
    let sink = check_again(&checked);
    let ids: Vec<_> = sink.errors.iter().map(|e| e.id).collect();
    assert_eq!(ids, ["type-condition"]);
}

/// Check `source` with the places of a fill sharing its work and with each apart. Both find `ids`.
fn refused_as_apart(source: &str, ids: &[&str]) {
    let file = contract_syntax::parse(source).unwrap();
    let apart = super::check_all(&file, true, |_| false, None).map(|_| ());
    let shared = super::check_all_with_holes(&file, true, |_| false, None).0;
    assert_eq!(
        shared
            .as_ref()
            .is_ok_and(|c| c.expanded.shared_calls().works()),
        ids.is_empty(),
        "{source}"
    );
    let shared = shared.map(|_| ());
    let shown = |r: &Result<(), Vec<super::TypeError>>| {
        let errors = r.as_ref().err().into_iter().flatten();
        errors
            .map(|e| (e.id, e.span, e.message.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&shared), shown(&apart), "{source}");
    let found: Vec<_> = shown(&apart).into_iter().map(|(id, ..)| id).collect();
    assert_eq!(found, ids, "{source}");
}

/// The checks read the request of the first arm for both. An error that only the second arm has,
/// or that each has in words of its own, is the one of a view with each arm apart.
#[test]
fn a_request_in_two_arms_is_refused_as_with_each_arm_apart() {
    let page = |arm: &str, other: &str, asks: &str| {
        format!(
            r#"type Page = {{ name: string }}
component App(wide: bool):
  state on = true
  view:
    column:
      if on:
        Frame(wide=wide):
          Ask(n=1)
component Frame(wide: bool):
  slot
  state open = true
  view:
    if {arm}:
      row:
        children
    elif {other}:
      column:
        children
component Ask(n: number):
  resource page = load(n){asks} as shape Page
  view:
    text page.name
"#
        )
    };
    for (arm, other, asks, ids) in [
        ("wide", "!wide", "", &[][..]),
        (
            "wide",
            "open",
            "",
            &["syntax-child-request-state", "type-unknown-name"],
        ),
        (
            "open",
            "wide",
            "",
            &["syntax-child-request-state", "type-unknown-name"],
        ),
        (
            "wide",
            "!wide",
            " when n",
            &["type-when-not-bool", "type-operand"],
        ),
    ] {
        let source = page(arm, other, asks);
        refused_as_apart(&source, ids);
    }
}

#[test]
fn a_root_request_or_task_cannot_follow_a_fill_into_an_optional_match() {
    let page = r#"component App(wide: bool, pick: number?):
  view:
    column:
      Frame(wide=wide, pick=pick):
        Child()
component Frame(wide: bool, pick: number?):
  slot
  view:
    if wide:
      row:
        children
    else:
      match pick:
        some(n):
          column:
            text n.toString()
            children
        none:
          text "None"
component Child:
"#;
    for child in [
        "  resource label = load() as shape string\n  view:\n    text label\n",
        "  state n = 0\n  action tick:\n    n = n + 1\n  task timer mount:\n    every(1000, tick)\n  view:\n    text n.toString()\n",
    ] {
        refused_as_apart(&format!("{page}{child}"), &["syntax-child-request-place"]);
    }
}

/// The second arm repeats the refusal of the first, which is listed once. The third arm has one of
/// its own, so it cannot read the nodes of the second.
#[test]
fn a_task_refused_twice_is_still_checked_in_a_third_arm() {
    let source = r#"component App(pick: number?, wide: bool):
  state count = 0
  action tick:
    count = count + 1
  view:
    column:
      if count > 0:
        Frame(pick=pick, wide=wide):
          Late(n=count, go=tick)
component Frame(pick: number?, wide: bool):
  slot
  state open = true
  view:
    if open:
      match pick:
        some(n):
          text n.toString()
          if wide:
            row:
              children
          else:
            column:
              children
        none:
          text "None"
    else:
      column:
        children
component Late(n: number, go: action()):
  task soon when n > 1 key=n:
    after(300, go)
  view:
    text "Late"
"#;
    refused_as_apart(
        source,
        &["syntax-child-request-place", "syntax-child-request-state"],
    );
}

/// One label inside `settled` calls of `Frame`, which each settle a choice among four arms, inside
/// `live` calls of `Pick`, which choose between two arms as the page runs.
fn settled_frames(live: usize, settled: usize) -> String {
    let mut source = String::from("component App:\n  state on = true\n  view:\n    column:\n");
    for depth in 0..live + settled {
        let call = if depth < live {
            "Pick(on=on, n=1)"
        } else {
            "Frame(n=1)"
        };
        source += &format!("{}{call}:\n", "  ".repeat(3 + depth));
    }
    let pad = "  ".repeat(3 + live + settled);
    source += &format!("{pad}row:\n{pad}  text \"label\"\n");
    source += "component Pick(on: bool, n: number):\n  slot\n  view:\n    if on && n == 1:\n      row:\n        children\n    else:\n      column:\n        children\n";
    source += "component Frame(n: number):\n  slot\n  view:\n";
    for (arm, test) in ["if n == 0", "elif n == 1", "elif n == 2", "else"]
        .iter()
        .enumerate()
    {
        source += &format!("    {test}:\n      view class=Look{arm}:\n        children\n");
    }
    for arm in 0..4 {
        source += &format!("style Look{arm}:\n  padding={arm}\n");
    }
    source
}

/// The checks read the label once. Lowering then reads the same program, in which each arm has
/// its own copy, so the page is not expanded a second time.
#[test]
fn a_settled_layout_shares_its_label_only_while_it_is_checked() {
    use contract_syntax::inline::expand_checked_selective;
    let file = contract_syntax::parse(&settled_frames(0, 1)).unwrap();
    let (expanded, errors) = expand_checked_selective(&file, true, &Default::default(), true);
    assert!(errors.is_empty(), "{errors:?}");
    let labels = |nodes: Vec<&contract_syntax::Node>| {
        let label = |n: &&&contract_syntax::Node| matches!(n, contract_syntax::Node::Element { tag, .. } if tag == "text");
        nodes.iter().filter(label).count()
    };
    let view = &expanded.root.view;
    let held = labels(contract_syntax::Node::walk_once(view).collect());
    assert_eq!(
        (held, labels(contract_syntax::Node::walk(view).collect())),
        (1, 4)
    );

    let shared = super::check_all_with_holes(&file, false, |_| false, None)
        .0
        .unwrap();
    let full = super::check_all(&file, false, |_| false, None).unwrap();
    assert!(!shared.expanded.for_checks());
    assert_eq!(shared.expanded.root.view, full.expanded.root.view);
    let view = &shared.expanded.root.view;
    assert_eq!(labels(contract_syntax::Node::walk_once(view).collect()), 4);
}

/// The sixth call makes 4,096 places, one of them the first. The seventh passes the limit, which
/// the count ahead of the expansion finds. A choice that it cannot decide leaves the limit to the
/// expansion.
#[test]
fn a_settled_layout_keeps_the_limit_on_copies() {
    for (live, settled, accepted) in [(0, 6, true), (0, 7, false), (10, 1, true), (11, 1, false)] {
        let file = contract_syntax::parse(&settled_frames(live, settled)).unwrap();
        let errors = |r: Result<super::Checked<'_>, _>| r.err().unwrap_or_default();
        let full = errors(super::check_all(&file, false, |_| false, None));
        let shared = errors(super::check_all_with_holes(&file, false, |_| false, None).0);
        assert_eq!(full.is_empty(), accepted, "{live} {settled}: {full:?}");
        assert_eq!(shared, full, "{live} {settled}");
    }
}

/// `--max-sites` counts every place, whether or not it has nodes of its own.
#[test]
fn a_settled_layout_keeps_the_limit_on_sites() {
    let excess = |limit, shared| {
        let mut file = contract_syntax::parse(&settled_frames(0, 1)).unwrap();
        contract_syntax::budget::Budget::attach(&mut file, Some(limit), None, |_| None);
        if shared {
            drop(super::check_all_with_holes(&file, false, |_| false, None));
        } else {
            drop(super::check_all(&file, false, |_| false, None));
        }
        (file.excess()).map(|e| (e.observed, e.span, e.components.clone()))
    };
    // A column, three conditions, and four arms of a view, a row and a label.
    for limit in 1..=16 {
        let full = excess(limit, false);
        assert_eq!(full.is_some(), limit < 16, "{limit}");
        assert_eq!(excess(limit, true), full, "{limit}");
    }
}

#[test]
fn a_shallow_choice_keeps_each_deeper_outlets_depth_error() {
    let mut source = String::from("component App:\n  view:\n    column:\n      Frame(n=0):\n");
    for i in 0..252 {
        source += &format!("{}view:\n", "  ".repeat(i + 4));
    }
    source += &format!("{}text \"end\"\n", "  ".repeat(256));
    source += r#"component Frame(n: number):
  slot
  view:
    if n == 0:
      view class=Plain:
        children
    elif n == 1:
      view class=Plain:
        children
    elif n == 2:
      view class=Plain:
        children
    else:
      view class=Plain:
        children
style Plain:
  padding=8
"#;
    let file = contract_syntax::parse(&source).unwrap();
    let full = super::check_all(&file, false, |_| false, None)
        .err()
        .unwrap();
    let shared = super::check_all_with_holes(&file, false, |_| false, None)
        .0
        .err()
        .unwrap();
    assert_eq!(full.len(), 2, "{full:?}");
    assert!(full.iter().all(|e| e.id == "syntax-inline-depth"));
    assert_eq!(shared, full);
}
