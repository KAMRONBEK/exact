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
