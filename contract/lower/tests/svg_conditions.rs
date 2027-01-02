//! A constant SVG condition leaves its taken arm in its place.
use contract_syntax::{inline::Owner, Node};
use exact_plan::RegionKind;

fn source(body: &str) -> String {
    format!(
        "component App\n  view\n    Icon(name=\"cart\")\n\ncomponent Icon\n  props\n    name: string\n  view\n    svg width=24 height=24 viewBox=\"0 0 24 24\"\n{body}\ncomponent Dot\n  state ink = \"red\"\n  view\n    circle cx=12 cy=12 r=8 fill=ink\n"
    )
}

/// Each body, the child states that the checker finds in an arm, and those the plan keeps.
fn cases() -> [(&'static str, usize, usize); 8] {
    [
        ("      if true\n        Dot()\n      else\n        Dot()\n", 2, 1),
        ("      if true\n        Dot()\n", 1, 1),
        ("      if name == \"cart\"\n        Dot()\n", 1, 1),
        ("      if name == \"search\"\n        Dot()\n", 1, 0),
        ("      if name == \"cart\"\n        Dot()\n      if name == \"search\"\n        Dot()\n", 2, 1),
        ("      if true\n        if true\n          Dot()\n", 1, 1),
        ("      if false\n        circle r=1\n      else\n        Dot()\n", 1, 1),
        ("      if true\n        circle r=1\n      else\n        g\n          if false\n            Dot()\n", 1, 0),
    ]
}

#[test]
fn constant_svg_conditions_leave_the_state_of_their_taken_arm() {
    let mut failures = Vec::new();
    for (body, owned, slots) in cases() {
        let file = contract_syntax::parse(&source(body)).unwrap();
        for mapped in [false, true] {
            let checked =
                contract_types::check_all(&file, mapped, contract_lower::tags::style, None)
                    .unwrap();
            let analysis = contract_analyze::check(&checked).unwrap();
            match contract_lower::lower_all(
                &checked,
                &analysis,
                None,
                mapped,
                contract_lower::Profile::Web,
                None,
            ) {
                Ok((plan, _)) => {
                    assert_eq!(plan.regions.len(), 0, "{body}");
                    assert_eq!(plan.slots.len(), slots, "{body}");
                    assert!(plan.slots.iter().all(|slot| slot.owner.is_none()), "{body}");
                    let owners = checked.expanded.owners.iter();
                    let arms = owners.filter(|o| matches!(o, Owner::Arm { .. }));
                    assert_eq!(arms.count(), owned, "{body}");
                }
                Err(errors) => failures.push(format!("{body}{errors:?}")),
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A row keeps a condition that is its whole content, so only one copy of the fill loses its child.
/// `with style` around its `children` keeps `Twice` inline, with a copy for each place.
#[test]
fn a_fill_that_loses_a_child_in_one_copy_leaves_other_arms_out() {
    let source = "component App\n  view\n    column\n      Twice()\n        if false\n          Box()\n      Icon(name=\"cart\")\n\ncomponent Twice\n  slot\n  view\n    column\n      with style(color=\"#112233\")\n        children\n      for x in [1] key=x\n        children\n\ncomponent Box\n  state wide = 4\n  view\n    column width=wide\n\ncomponent Icon\n  props\n    name: string\n  view\n    svg width=24 height=24 viewBox=\"0 0 24 24\"\n      if name == \"search\"\n        Dot()\n\ncomponent Dot\n  state ink = \"red\"\n  view\n    circle cx=12 cy=12 r=8 fill=ink\n";
    let file = contract_syntax::parse(source).unwrap();
    let checked = contract_types::check(&file, contract_lower::tags::style).unwrap();
    let analysis = contract_analyze::check(&checked).unwrap();
    let plan = contract_lower::lower(&checked, &analysis, None).unwrap();
    let kinds: Vec<_> = plan.regions.iter().map(|region| region.kind).collect();
    assert_eq!(kinds, [RegionKind::Each, RegionKind::When]);
    assert_eq!(plan.slots.len(), 1);
}

/// An arm that never shows is checked like any other, also when a component in it has state.
#[test]
fn an_excluded_svg_arm_is_checked() {
    for body in [
        "      if false\n        Dot()\n",
        "      if true\n        circle r=1\n      else\n        Dot()\n",
    ] {
        let source = source(body).replace("fill=ink", "fill=ink padding=4");
        let file = contract_syntax::parse(&source).unwrap();
        let checked = contract_types::check(&file, contract_lower::tags::style).unwrap();
        let analysis = contract_analyze::check(&checked).unwrap();
        let refused = contract_lower::lower(&checked, &analysis, None).unwrap_err();
        assert_eq!(refused.id, "lower-svg-attr", "{body}");
    }
}

#[test]
fn removing_the_owner_region_is_refused_for_missing_child_state_region() {
    let live = "      if name.length > 2\n        Dot()\n";
    let file = contract_syntax::parse(&source(live)).unwrap();
    let mut checked = contract_types::check(&file, contract_lower::tags::style).unwrap();
    let analysis = contract_analyze::check(&checked).unwrap();
    let Node::Element { children, .. } = &mut checked.expanded.root.view[0] else {
        panic!("svg")
    };
    let Node::When { then, .. } = children.remove(0) else {
        panic!("condition")
    };
    *children = then;
    let error = contract_lower::lower(&checked, &analysis, None).unwrap_err();
    assert_eq!(error.id, "lower-row-slot");
    assert!(
        error
            .message
            .contains("names a region that was not lowered"),
        "{error}"
    );
}

// Each syntax kind generates its arm and records the regions that a constant condition leaves.
// No wildcard: a new kind needs an explicit folding decision here.
fn arm_for(kind: &Node) -> (&'static str, usize, &'static str) {
    match kind {
        Node::Element { .. } => ("circle r=1", 0, "folded: a plain shape has no arm scope"),
        Node::Use { .. } => ("Dot()", 0, "folded: state in the arm belongs to the page"),
        Node::Children { .. } => (
            "Wrap()\n  Dot()",
            0,
            "folded: a fill's state belongs to the page",
        ),
        Node::When { .. } => (
            "if true\n  Dot()",
            0,
            "folded: both conditions are constant",
        ),
        Node::Each { .. } => (
            "for x in [1] key=x\n  circle r=x",
            2,
            "kept: a list introduces an item frame",
        ),
        Node::Match { .. } => (
            "match some(1)\n  case some(x)\n    circle r=x\n  case none\n    circle r=1",
            2,
            "kept: a match introduces a binding frame",
        ),
        Node::MatchArms { .. } => (
            "match some(1)\n  case some(x)\n    circle r=x\n  case none\n    circle r=1",
            2,
            "kept: multi-arm match introduces arm frames",
        ),
        Node::Let { .. } => (
            "let r = 1\ncircle r=r",
            2,
            "kept: view let introduces a binding",
        ),
        Node::WithStyle { .. } => (
            "with style(color=\"red\")\n  circle r=1",
            2,
            "kept: with style introduces an inherited style frame",
        ),
        Node::Empty(_) | Node::Hole(_) | Node::Section { .. } | Node::Slot { .. } => {
            ("circle r=1", 0, "normalized away before lowering")
        }
    }
}

#[test]
fn syntax_node_kinds_generate_folded_and_kept_svg_arms() {
    let kinds = contract_syntax::parse("component Kinds:\n  view:\n    circle r=1\n    Dot()\n    children\n    if true:\n      circle r=1\n    for x in [1] key=x:\n      circle r=x\n    match some(1):\n      some(x):\n        circle r=x\n      none:\n        circle r=1\n").unwrap();
    let mut accepted = 0;
    for kind in &kinds.components[0].view {
        let (arm, expected, reason) = arm_for(kind);
        for condition in ["true", "false"] {
            let body = format!(
                "      if {condition}\n{}\n",
                arm.lines()
                    .map(|line| format!("        {line}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            let source =
                source(&body) + "\ncomponent Wrap\n  slot\n  view\n    g\n      children\n";
            let file = contract_syntax::parse(&source).unwrap();
            let checked = contract_types::check(&file, contract_lower::tags::style).unwrap();
            let analysis = contract_analyze::check(&checked).unwrap();
            let plan = contract_lower::lower(&checked, &analysis, None)
                .unwrap_or_else(|error| panic!("{reason}: {error}"));
            assert_eq!(
                plan.regions.len(),
                expected,
                "{reason}, condition={condition}"
            );
            accepted += 1;
        }
        eprintln!("{reason}");
    }
    assert_eq!(accepted, 12);
}

#[test]
fn a_literal_condition_in_the_root_leaves_its_childs_state_to_the_page() {
    let file = contract_syntax::parse("component App\n  view\n    svg width=24 height=24 viewBox=\"0 0 24 24\"\n      if true\n        Dot()\n\ncomponent Dot\n  state ink = \"red\"\n  view\n    circle cx=12 cy=12 r=8 fill=ink\n").unwrap();
    let checked = contract_types::check(&file, contract_lower::tags::style).unwrap();
    let analysis = contract_analyze::check(&checked).unwrap();
    let plan = contract_lower::lower(&checked, &analysis, None).unwrap();
    assert_eq!((plan.regions.len(), plan.slots.len()), (0, 1));
    assert!(plan.slots[0].owner.is_none());
}
