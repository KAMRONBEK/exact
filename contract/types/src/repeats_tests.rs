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
