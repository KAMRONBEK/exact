use super::*;
fn fixture(source: &str) -> exact_plan::Plan {
    contract::compile(source).unwrap()
}
#[test]
fn leaf_updates_require_direct_leaf_reads_and_refuse_every_missing_hook() {
    let compiled = fixture(include_str!(
        "../../apps/web-fixture/turn-shop/app.contract"
    ));
    let plan = Plan::new(&compiled);
    plan.facts.binding_graph.set(true);
    assert_eq!(slots(&plan).len(), 1);
    assert!(enabled(&plan));
    plan.facts.binding_graph.set(false);
    assert!(!enabled(&plan));
    plan.facts.binding_graph.set(true);
    let source = include_str!("mutation.js");
    assert!(turn(&plan, source.into()).is_ok());
    for seed in [String::new(), "/*turn.validate*/prepared=view();".repeat(2)] {
        assert!(turn(
            &plan,
            source.replace("/*turn.validate*/prepared=view();", &seed)
        )
        .is_err());
    }
    let attach = "node._row=row;";
    assert!(wire(&plan, attach.into()).is_ok());
    for to in [String::new(), attach.repeat(2)] {
        assert!(wire(&plan, to).is_err());
    }
    for expression in ["quantity.trim()", "quantity + \"x\""] {
        let source = include_str!("../../apps/web-fixture/turn-shop/app.contract").replace(
            "text quantity testId=",
            &format!("text ({expression}) testId="),
        );
        let compiled = fixture(&source);
        let plan = Plan::new(&compiled);
        plan.facts.binding_graph.set(true);
        assert!(!enabled(&plan), "{expression}");
        assert_eq!(wire(&plan, "unselected".into()).unwrap(), "unselected");
    }
}

#[test]
fn leaf_work_counts_every_call_and_iteration() {
    let source = include_str!("leaf-updates.js");
    let work = crate::tests::form(source, &["work"]);
    let count = "$work.leafWork++;";
    for from in ["function leaf", "for(const ", "for(let "] {
        for (at, _) in work.match_indices(from) {
            let line = work[at..].lines().next().unwrap();
            let (header, body) = line.split_once("{").unwrap();
            // Clearing the caches and wrapping both stores do no work for a leaf.
            let whole = header.contains("leafClear") || header.contains("[kind,cache]");
            assert_eq!(body.starts_with(count), !whole, "{header}");
        }
    }
    assert!(!crate::tests::form(source, &[]).contains(count));
}

#[test]
fn nonrepeated_scalar_readers_select_no_leaf_runtime() {
    let compiled = fixture(include_str!("../../apps/web-fixture/saves/app.contract"));
    let plan = Plan::new(&compiled);
    plan.facts.binding_graph.set(true);
    assert!(!enabled(&plan));
    assert_eq!(wire(&plan, "unselected".into()).unwrap(), "unselected");
}

#[test]
fn only_passive_resource_items_elide_scopes_in_release() {
    let source = include_str!("../../apps/web-fixture/saves/app.contract");
    for (from, to, scoped) in [
        ("text note.title", "text note.title", false),
        ("text note.title", "text title", true),
        (
            "text note.title",
            "button width=60 height=40 press=save aria-label=note.title",
            true,
        ),
        ("key=note.id", "key=currentId", true),
        (
            "component App:",
            "type Device = { width: number }\ncomponent App:\n  resource device = exactViewport() as shape Device",
            true,
        ),
    ] {
        let compiled = fixture(&source.replacen(from, to, 1));
        let mut plan = Plan::new(&compiled);
        plan.facts.binding_graph.set(true);
        assert!(crate::bindings::scoped(&plan));
        plan.facts.release_single_session = true;
        assert_eq!(crate::bindings::scoped(&plan), scoped, "{to}");
    }
}

#[test]
fn only_the_row_of_a_component_depends_on_its_arguments() {
    // Two uses keep the component. The compiler inlines one.
    let rows = |label: &str| {
        let compiled = fixture(&format!(
            "component App:\n  state word = \"a\"\n  derive loud = `${{word}}!`\n  action next:\n    word = `${{word}}b`\n  view:\n    column:\n      button \"Next\" press=next\n      column:\n        Badge(label={label})\n        Badge(label=\"fixed\")\n      column:\n        for i in range(3) key=i:\n          text word\ncomponent Badge(label: string):\n  view:\n    text label\n"
        ));
        let plan = Plan::new(&compiled);
        plan.facts.binding_graph.set(true);
        assert!(enabled(&plan), "{label}");
        let rows = plan.nodes_at(Some(NodesId(0)), None).map(|(id, _)| {
            let scope = Default::default();
            let row = crate::bindings::row_plan(&plan, id, &scope, false).unwrap();
            let reads = row.deps.contains(&"s0".into());
            // A pane that can be covered has a cache of its own.
            let mut census = crate::census::Census::default();
            let pane = crate::bindings::hidden(
                &plan,
                id,
                &scope,
                ",inert:covered",
                false,
                "rows".into(),
                &mut census,
            );
            assert_eq!(pane.unwrap().contains("s0"), reads, "{label}");
            reads
        });
        rows.collect::<Vec<_>>()
    };
    // The button, the badges and the list.
    assert_eq!(rows("\"fixed\""), [false, false, false]);
    assert_eq!(rows("word"), [false, true, false]);
    assert_eq!(rows("loud"), [false, true, false]);
}
