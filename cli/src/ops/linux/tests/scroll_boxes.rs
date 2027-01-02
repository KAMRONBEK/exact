//! What `exact check` asks of Linux and of Windows to choose the boxes that become scroll views.
use exact_plan::Plan;
use exact_schema::NodeType;
use std::cell::Cell;

/// Boxes that scroll by `overflow-y`. With `refused`, a condition chooses the `display` of every
/// second one, which a scroll view does not take.
fn boxes(count: usize, refused: bool) -> String {
    let mut source = String::from(
        "component App:\n  state on = true\n  action turn:\n    on = !on\n  view:\n    column:\n      button \"Turn\" press=turn\n",
    );
    for i in 0..count {
        let display = match refused && i % 2 == 1 {
            true => " display=(on ? \"block\" : \"none\")",
            false => "",
        };
        source += &format!(
            "      view height=40 width=120{display} overflow-y=\"auto\":\n        text \"Row {i}\"\n"
        );
    }
    source
}

/// The inspections of the whole plan that the search for scroll views takes on each system, and the
/// scroll views that it finds.
fn search(source: &str) -> [(usize, usize); 2] {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    std::fs::write(&path, source).unwrap();
    std::fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"test.scroll","name":"Scroll"}}"#,
    )
    .unwrap();
    ["linux", "windows"].map(|target| {
        let compiled = contract::compile_path_ported_for_target(&path, target).unwrap();
        let contract::PortCompiled::Ordinary(mut plan, map) = compiled else {
            panic!("an app without a collection");
        };
        let taken = Cell::new(0);
        let app = exact_windows_api::App::default();
        map.select_scroll_views(&mut plan, |plan: &Plan, site| {
            taken.set(taken.get() + 1);
            match target {
                "linux" => super::super::refusals(&map, plan, site)
                    .into_iter()
                    .collect(),
                _ => exact_windows_api::scrolling(plan, &app, site),
            }
        });
        let scrolls = |node: &exact_plan::NodesRow| node.node_type == NodeType::ScrollView as u8;
        (taken.get(), plan.nodes.iter().filter(scrolls).count())
    })
}

#[test]
fn more_scroll_boxes_take_no_more_inspections() {
    for refused in [false, true] {
        let few = search(&boxes(4, refused)).map(|(taken, _)| taken);
        let many = search(&boxes(32, refused)).map(|(taken, _)| taken);
        assert_eq!(few, many, "refused {refused}");
        assert!(many.iter().all(|&taken| taken <= 6), "{many:?}");
    }
}

/// Windows looks at the display of a scroll view only when no other box is left to refuse.
#[test]
fn windows_refuses_each_box_that_it_refuses_alone() {
    let scroll_views = |source: &str| search(source)[1].1;
    assert_eq!(scroll_views(&boxes(8, false)), 8);
    assert_eq!(scroll_views(&boxes(8, true)), 4);
}
