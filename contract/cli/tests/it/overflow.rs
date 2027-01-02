//! Layout boxes keep their authored layout when the host takes over scrolling.
use exact_kernel_style::NodeType;
use exact_plan::{NodesId, Plan};

fn native(source: &str, host: &str) -> Plan {
    let (mut plan, map) =
        contract::compile_path_source_mapped(std::path::Path::new("app.contract"), source).unwrap();
    map.select_native_scroll_views(&mut plan, host, |_, _| ());
    plan
}

#[test]
fn layout_boxes_scroll_on_the_axes_requested_by_the_winning_rows() {
    use exact_scene::{flag, Kind, ScrollExtent};
    let plan = native(
        r#"style Pane:
  overflow="hidden scroll"

component App:
  view:
    column width=120:
      column testId="vertical" height=40 overflow-y="auto":
        view height=40 flex-shrink=0
        view height=40 flex-shrink=0
      row testId="horizontal" height=40 overflow-x="auto":
        view width=120 height=40 flex-shrink=0
        view width=120 height=40 flex-shrink=0
      view testId="class" class=Pane height=40:
        view height=80
      box testId="override" class=Pane height=40 overflow-y="hidden":
        view height=80
      column testId="clip" height=40 overflow-x="hidden":
        view height=80 flex-shrink=0
      Panel(policy="auto")

component Panel(policy: enum<"auto", "hidden">):
  view:
    box testId="argument" height=40 overflow=policy:
      view height=80
"#,
        "ios",
    );
    let (snapshot, scene) = crate::exact_runner::first_scene(plan, 320., 480.);
    // Zero leaves a fitting axis to the host. A hidden axis is capped at the port.
    for (name, size) in [
        ("vertical", (0., 80.)),
        ("horizontal", (240., 0.)),
        ("class", (120., 80.)),
        ("argument", (0., 80.)),
    ] {
        let id = snapshot.find_by_test_id(name).unwrap();
        let node = scene.item(id).unwrap().node;
        assert_eq!(node.kind, Kind::Scroll as u32, "{name}");
        assert_ne!(node.flags & flag::SCROLLS, 0, "{name}");
        assert_eq!((node.width, node.height), (120., 40.), "{name}");
        let extent = scene.row::<ScrollExtent>(id).unwrap().0;
        assert_eq!((extent.width, extent.height), size, "{name}");
    }
    for name in ["override", "clip"] {
        let id = snapshot.find_by_test_id(name).unwrap();
        assert_eq!(
            scene.item(id).unwrap().node.kind,
            Kind::Box as u32,
            "{name}"
        );
        assert!(scene.row::<ScrollExtent>(id).is_none(), "{name}");
    }
}

#[test]
fn a_box_whose_tag_only_adds_a_role_scrolls() {
    for tag in [
        "main",
        "header",
        "nav",
        "section",
        "footer",
        "article",
        "aside",
        "blockquote",
        "fieldset",
        "ul",
        "ol",
        "li",
    ] {
        for (host, axis) in [("ios", "y"), ("macos", "y"), ("android", "y"), ("ios", "x")] {
            let plan = native(
                &format!("component App:\n  view:\n    {tag} height=40 overflow-{axis}=\"auto\":\n      view height=80 flex-shrink=0\n"),
                host,
            );
            let kind = plan.node(NodesId(0)).node_type;
            assert_eq!(kind, NodeType::ScrollView as u8, "{tag} {host} {axis}");
        }
    }
    assert_root_view(r#"dialog height=40 overflow-y="auto""#, "ios");
    assert_root_view(
        "details height=40 overflow-y=\"auto\":\n      summary \"More\"",
        "ios",
    );
}

#[test]
fn a_popover_scrolls_inside_its_box_and_takes_no_room() {
    use exact_scene::{Kind, ScrollExtent};
    // Chrome gives the same heights at this viewport.
    for (panel, height) in [
        (r#"column height=120 overflow="auto""#, 120.),
        (r#"column max-height=120 overflow-y="auto""#, 120.),
        (r#"column overflow="auto""#, 844.),
        (r#"column aspect-ratio="2" overflow="auto""#, 120.),
        (r#"column aspect-ratio="2""#, 120.),
        ("scroll height=120", 120.),
        ("list height=120", 120.),
    ] {
        for host in ["ios", "macos", "android"] {
            let plan = native(
                &format!(
                    r#"component App:
  view:
    column:
      {panel} width=240 id="panel" popover="manual" testId="panel":
        view height=1200 flex-shrink=0
      view height=10 testId="after"
"#
                ),
                host,
            );
            let (snapshot, scene) = crate::exact_runner::first_scene(plan, 390., 844.);
            let id = |name| snapshot.find_by_test_id(name).unwrap();
            let node = |name| scene.item(id(name)).unwrap().node;
            let context = format!("{panel} {host}");
            assert_eq!(node("after").y, 0., "{context}");
            assert_eq!(node("panel").kind, Kind::Scroll as u32, "{context}");
            assert_eq!(node("panel").height, height, "{context}");
            let extent = scene.row::<ScrollExtent>(id("panel")).unwrap().0;
            assert_eq!(extent.height, 1200., "{context}");
        }
    }
}

#[test]
fn a_popover_with_a_limited_height_scrolls_unless_its_overflow_says_otherwise() {
    use exact_scene::{Kind, ScrollExtent};
    // Chrome gives the same heights and scroll ranges at this viewport.
    for (panel, height, scrolls) in [
        ("column height=120", 120., true),
        ("column max-height=120", 120., true),
        (r#"column height="50%""#, 422., true),
        (r#"column height=120 position="sticky" top=0"#, 120., true),
        (r#"column height=120 overflow="visible""#, 120., false),
        (r#"column height=120 overflow="hidden""#, 120., false),
    ] {
        for popover in [r#""manual""#, r#"(on ? "manual" : "auto")"#] {
            for host in ["ios", "macos", "android"] {
                let plan = native(
                    &format!(
                        r#"component App:
  state on = true
  view:
    column:
      {panel} width=240 id="panel" popover={popover} testId="panel":
        view height=1200 flex-shrink=0
      view height=10 testId="after"
"#
                    ),
                    host,
                );
                let (snapshot, scene) = crate::exact_runner::first_scene(plan, 390., 844.);
                let id = |name| snapshot.find_by_test_id(name).unwrap();
                let node = |name| scene.item(id(name)).unwrap().node;
                let context = format!("{panel} {popover} {host}");
                assert_eq!(node("after").y, 0., "{context}");
                assert_eq!(node("panel").height, height, "{context}");
                assert_eq!(
                    node("panel").kind == Kind::Scroll as u32,
                    scrolls,
                    "{context}"
                );
                if scrolls {
                    let extent = scene.row::<ScrollExtent>(id("panel")).unwrap().0;
                    assert_eq!(extent.height, 1200., "{context}");
                }
            }
        }
    }
}

#[test]
fn a_popover_that_needs_no_scroller_keeps_its_view() {
    for panel in [
        r#"column popover="auto""#,
        r#"column popover="auto" height="auto" max-height="none""#,
        r#"column popover="auto" height="AUTO" max-height="NONE""#,
        // `unset` is the property's initial value, not the browser's default for a popover.
        r#"column popover="auto" height=120 overflow="unset""#,
        r#"column popover=(on ? some("auto") : none) height=120"#,
    ] {
        let source =
            format!("component App:\n  state on = true\n  view:\n    column:\n      {panel}\n");
        let kind = native(&source, "macos").node(NodesId(1)).node_type;
        assert_eq!(kind, NodeType::View as u8, "{panel}");
    }
}

#[test]
fn a_popover_with_a_ratio_and_visible_overflow_grows_with_its_content() {
    for host in ["ios", "macos", "android"] {
        let plan = native(
            r#"component App:
  view:
    column:
      column id="panel" popover="manual" width=240 aspect-ratio="2" overflow="visible" testId="panel":
        view height=200 flex-shrink=0
      view height=10 testId="after"
"#,
            host,
        );
        let (snapshot, scene) = crate::exact_runner::first_scene(plan, 390., 844.);
        let node = |name| {
            let id = snapshot.find_by_test_id(name).unwrap();
            scene.item(id).unwrap().node
        };
        assert_eq!(node("panel").height, 200., "{host}");
        assert_eq!(node("after").y, 0., "{host}");
    }
}

fn assert_root_view(body: &str, host: &str) {
    let plan = native(&format!("component App:\n  view:\n    {body}\n"), host);
    let root = plan.node(NodesId(0));
    assert_eq!(root.node_type, NodeType::View as u8, "{body}");
}

#[test]
fn reversed_overflow_keeps_the_box_layout() {
    for (tag, axis) in [("row", "x"), ("column", "y")] {
        assert_root_view(
            &format!(r#"{tag} overflow-{axis}="auto" flex-direction="{tag}-reverse""#),
            "ios",
        );
    }
}

#[test]
fn overflow_keeps_the_view_that_paints_a_gradient() {
    assert_root_view(
        r#"column overflow-y="auto" background-image="linear-gradient(#ff0000, #0000ff)""#,
        "ios",
    );
}

#[test]
fn one_refused_box_does_not_disable_its_scrolling_sibling() {
    let plan = native(
        r#"component App:
  view:
    column:
      column height=60 overflow-y="auto" flex-direction="column-reverse"
      row width=60 overflow-x="auto"
"#,
        "ios",
    );
    assert_eq!(plan.node(NodesId(1)).node_type, NodeType::View as u8);
    assert_eq!(plan.node(NodesId(2)).node_type, NodeType::ScrollView as u8);
}

#[test]
fn a_panel_with_computed_display_and_its_flow_child_remain_views() {
    let plan = native(
        r#"component App:
  state on = true
  view:
    view display=(on ? "block" : "none") overflow="auto":
      view overflow="auto"
"#,
        "ios",
    );
    for id in [0, 1] {
        assert_eq!(
            plan.node(NodesId(id)).node_type,
            NodeType::View as u8,
            "{id}"
        );
    }
}

#[test]
fn overflow_keeps_view_only_paint_and_selection() {
    for attr in [
        r#"outline="none""#,
        r#"outline-style="none""#,
        r#"user-select="none""#,
        r#"rotate="45deg""#,
        r#"-exact-layout-transition="300ms ease""#,
    ] {
        assert_root_view(&format!(r#"view overflow="auto" {attr}"#), "android");
    }
}

#[test]
fn a_glass_group_accepts_a_non_scrolling_overflow_argument() {
    let plan = native(
        r#"component App:
  view:
    Panel(policy="hidden")

component Panel(policy: enum<"visible", "hidden">):
  view:
    column glassGroup=8 overflow-x=policy
"#,
        "ios",
    );
    assert_eq!(plan.node(NodesId(0)).node_type, NodeType::View as u8);
}

#[test]
fn an_existing_refusal_does_not_hide_a_new_one_or_block_other_boxes() {
    let plan = native(
        r#"component App:
  view:
    column:
      view user-select="text"
      column height=60 overflow-y="auto" flex-direction="column-reverse"
      row width=60 overflow-x="auto"
"#,
        "android",
    );
    assert_eq!(plan.node(NodesId(2)).node_type, NodeType::View as u8);
    assert_eq!(plan.node(NodesId(3)).node_type, NodeType::ScrollView as u8);
}

#[test]
fn many_admitted_scroll_boxes_are_checked_in_one_batch() {
    use std::cell::Cell;
    use std::fmt::Write;

    let mut source = String::from("component App:\n  view:\n    column:\n");
    for i in 0..32 {
        writeln!(
            source,
            "      column testId=\"box-{i}\" height=40 overflow-y=\"auto\":\n        view height=80"
        )
        .unwrap();
    }
    let (mut plan, map) =
        contract::compile_path_source_mapped(std::path::Path::new("app.contract"), &source)
            .unwrap();
    let calls = Cell::new(0usize);
    map.select_native_scroll_views(&mut plan, "macos", |_, _| {
        calls.set(calls.get() + 1);
    });
    assert_eq!(calls.get(), 2);
    let promoted = plan
        .nodes
        .iter()
        .filter(|n| n.node_type == NodeType::ScrollView as u8)
        .count();
    assert_eq!(promoted, 32);
}

#[test]
fn refused_scroll_boxes_share_inspections_of_the_plan() {
    use std::cell::Cell;
    let gradient = r##"background-image="linear-gradient(#ff0000, #0000ff)""##;
    let mut source = String::from("component App:\n  view:\n    column:\n");
    for i in 0..24 {
        source += &format!(
            r#"      column testId="refused-{i}" height=40 overflow-y="auto" {gradient}:
        column testId="inner-{i}" height=40 overflow-y="auto":
          column testId="deep-{i}" height=40 overflow-y="auto" {gradient}
      column testId="admitted-{i}" height=40 overflow-y="auto"
      Card()
"#
        );
    }
    source += &format!(
        r#"component Card:
  view:
    column testId="card" height=40 overflow-y="auto" {gradient}
"#
    );
    let (mut plan, map) =
        contract::compile_path_source_mapped(std::path::Path::new("app.contract"), &source)
            .unwrap();
    let calls = Cell::new(0);
    map.select_native_scroll_views(&mut plan, "ios", |_, _| calls.set(calls.get() + 1));
    // The plan as written, every box at once, and at most two for each of the three layers.
    assert!(calls.get() <= 8, "{} inspections", calls.get());
    let gradients = |n: &exact_plan::NodesRow| {
        n.bindings.iter().any(|id| {
            let b = plan.binding(id);
            b.kind == exact_plan::BindingKind::Style
                && b.id == exact_kernel_style::StyleId::BackgroundImage as u16
        })
    };
    let scrolls = |n: &exact_plan::NodesRow| n.node_type == NodeType::ScrollView as u8;
    let refused: Vec<_> = plan.nodes.iter().filter(gradients).collect();
    assert_eq!(refused.len(), 49);
    assert!(!refused.iter().any(scrolls));
    assert_eq!(plan.nodes.iter().filter(scrolls).count(), 48);
}

/// A presenter can refuse a box without naming it.
#[test]
fn a_refusal_without_a_site_leaves_only_its_own_box_alone() {
    let mut source = String::from("component App:\n  view:\n    column:\n");
    for i in 0..8 {
        source += &format!("      column testId=\"box-{i}\" height=40 overflow-y=\"auto\"\n");
    }
    for wrong_site in [false, true] {
        let (mut plan, map) =
            contract::compile_path_source_mapped(std::path::Path::new("app.contract"), &source)
                .unwrap();
        map.select_presented_scroll_views(&mut plan, "ios", |p, _, site| {
            let refused = p.node(NodesId(4)).node_type == NodeType::ScrollView as u8;
            if refused && wrong_site {
                site(exact_core_plan::AdmissionSite::Node(NodesId(2)), "refused");
            }
            refused
        });
        for id in 1..=8 {
            let scrolls = plan.node(NodesId(id)).node_type == NodeType::ScrollView as u8;
            assert_eq!(scrolls, id != 4, "{id} {wrong_site}");
        }
    }
}

/// The choice that the search has to match: each box in plan order, with an inspection of its own.
fn select_one_by_one<E: Eq>(
    map: &contract::SourceMap,
    plan: &mut Plan,
    inspect: impl Fn(&Plan) -> E,
) {
    // A search that refuses nothing marks every box that it tries.
    let mut all = plan.clone();
    map.select_scroll_views(&mut all, |_, _| ());
    let original = inspect(plan);
    for id in 0..plan.nodes.len() {
        let was = plan.node(exact_plan::NodesId(id as u32)).node_type;
        if all.node(exact_plan::NodesId(id as u32)).node_type == was {
            continue;
        }
        plan.nodes.to_mut()[id].node_type = NodeType::ScrollView as u8;
        if inspect(plan) != original {
            plan.nodes.to_mut()[id].node_type = was;
        }
    }
}

/// A target that stops at its first kind of refusal, as Linux and Windows do, names the boxes of
/// the next kind only once those of the first are views again.
#[test]
fn the_inspections_do_not_grow_with_the_scroll_boxes() {
    let inspections = |boxes: u32| {
        let mut source = String::from("component App:\n  view:\n    column:\n");
        for i in 0..boxes {
            source += &format!("      column testId=\"{i}\" height=40 overflow-y=\"auto\"\n");
        }
        let (mut plan, map) =
            contract::compile_path_source_mapped(std::path::Path::new("app.contract"), &source)
                .unwrap();
        let count = std::cell::Cell::new(0);
        let inspect = |p: &Plan| {
            let refused = |rest: u32| {
                (1..=boxes)
                    .filter(|id| id % 3 == rest)
                    .map(NodesId)
                    .filter(|&id| p.node(id).node_type == NodeType::ScrollView as u8)
                    .collect::<Vec<_>>()
            };
            let first = refused(1);
            match first.is_empty() {
                true => refused(2),
                false => first,
            }
        };
        let mut sequential = plan.clone();
        select_one_by_one(&map, &mut sequential, |p| !inspect(p).is_empty());
        map.select_scroll_views(&mut plan, |p, site| {
            count.set(count.get() + 1);
            let refused = inspect(p);
            for &id in &refused {
                site(exact_core_plan::AdmissionSite::Node(id), "refused");
            }
            !refused.is_empty()
        });
        let kinds = |p: &Plan| p.nodes.iter().map(|n| n.node_type).collect::<Vec<_>>();
        assert_eq!(kinds(&plan), kinds(&sequential));
        count.get()
    };
    let few = inspections(6);
    assert_eq!(few, inspections(48));
    assert!(few <= 6, "{few}");
}

#[test]
fn batch_scroll_selection_matches_sequential_with_mixed_refusals() {
    let source = r#"component App:
  state on = true
  view:
    column:
      column height=40 overflow-y="auto":
        view height=80
      column height=40 overflow-y="auto" flex-direction="column-reverse":
        view height=80
      row width=60 overflow-x="auto":
        view width=120
      column height=40 overflow-y="auto" background-image="linear-gradient(#ff0000, #0000ff)":
        view height=80
      view display=(on ? "block" : "none") overflow="auto":
        view overflow="auto"
      column height=40 overflow-y="auto":
        list listStyle="none" height=40:
          view height=80
      view width=120 height=(on ? 80 : 40) overflow-y="auto":
        view position="relative" top=(on ? "50%" : "25%") height=90
      column height=40 overflow-y="auto":
        column height=20 overflow-y="auto":
          view height=40
"#;
    for host in ["ios", "macos", "android"] {
        let (mut batched, map) =
            contract::compile_path_source_mapped(std::path::Path::new("app.contract"), source)
                .unwrap();
        let mut sequential = batched.clone();
        map.select_native_scroll_views(&mut batched, host, |_, _| ());
        select_one_by_one(&map, &mut sequential, |p| {
            let (links, target) = contract::target_links(host, p);
            let mut sites = Vec::new();
            let missing = links
                .admit_on(target, p, |id, key| sites.push((id, key.to_owned())))
                .map(|a| a.missing);
            let android = (host == "android").then(|| {
                exact_core_link::android_presenter_refusals(p)
                    .map(|r| (r.key, r.message, r.sites))
                    .collect::<Vec<_>>()
            });
            (missing, sites, android)
        });
        let batch_kinds: Vec<u8> = batched.nodes.iter().map(|n| n.node_type).collect();
        let seq_kinds: Vec<u8> = sequential.nodes.iter().map(|n| n.node_type).collect();
        assert_eq!(batch_kinds, seq_kinds, "{host}");
        assert!(
            batch_kinds.contains(&(NodeType::ScrollView as u8)),
            "{host}"
        );
    }
}

#[test]
fn equal_refusal_counts_can_refer_to_different_scroll_boxes() {
    let source = r#"component App:
  state on = true
  view:
    column:
      view display="flex" flex-direction="row" width=100 height=40 flex-shrink=0 overflow-x=(on ? "auto" : "scroll") overflow-y="hidden":
        view width=240 height=20 flex-shrink=0
      view display=(on ? "block" : "none") overflow="auto":
        view height=20
"#;
    let (mut plan, map) =
        contract::compile_path_source_mapped(std::path::Path::new("app.contract"), source).unwrap();
    let links = exact_core_plan::Links {
        native: Some(&exact_core_plan::native_tables::NativeTables::GTK),
        ..exact_core_link::dynamic_images(exact_core_plan::StyleColumn::Neutral)
    };
    // A scroll view admits the first box's bound overflow but refuses the
    // second box's bound display. Linux reports one computed style either way.
    let missing = |p: &Plan| links.admit(p).unwrap().missing;
    assert!(!missing(&plan).is_empty());
    let mut both = plan.clone();
    both.nodes.to_mut()[1].node_type = NodeType::ScrollView as u8;
    assert!(missing(&both).is_empty());
    both.nodes.to_mut()[3].node_type = NodeType::ScrollView as u8;
    assert_eq!(missing(&both), missing(&plan));
    select_one_by_one(&map, &mut plan, missing);
    for id in [1, 3] {
        assert_eq!(plan.node(NodesId(id)).node_type, NodeType::View as u8);
    }
    for host in ["ios", "macos", "android"] {
        let mut batched = plan.clone();
        map.select_native_scroll_views(&mut batched, host, |_, _| ());
        for id in [1, 3] {
            assert_eq!(
                batched.node(NodesId(id)).node_type,
                NodeType::View as u8,
                "{host}"
            );
        }
    }
}
