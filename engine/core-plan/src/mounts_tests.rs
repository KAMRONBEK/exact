use super::*;
use crate::{state, tests::DYNAMIC, visibility, Links, COMPONENTS, HIDDEN_TEXT};

#[test]
fn text_selection_alone_needs_no_component_cleanup() {
    type TextOnly<'p> = crate::StyleOptOuts<'p, { crate::support::PLAIN_TEXT_NONE }>;
    assert!(!core::mem::needs_drop::<TextOnly<'_>>());
}

#[test]
fn a_local_text_run_needs_only_the_result_vector_across_a_region() {
    let plan = contract::compile(
        r#"component App:
  state shown = true
  view:
    column user-select="text":
      if shown:
        text:
          text "One"
          text "Two" user-select="none"
"#,
    )
    .unwrap();
    let run = plan.nodes.iter().last().unwrap();
    let paragraph = run.parent.unwrap();
    let text = plan.node(paragraph);
    assert!(text.parent.is_none() && text.arm.is_some());
    let group = enclosing_row(&plan, &text).unwrap();
    let mut cache = ComponentCache::default();
    let mounts = Mounts::<{ crate::support::PLAIN_TEXT_NONE }>::new(&plan, &mut cache);
    let (allocations, _) = state::work_tests::allocation_work(|| {
        let parents = mounts.ancestors_until(run.parent, run.arm, None, |id, _, _| id == group);
        assert_eq!(parents, [paragraph, group]);
    });
    assert!(
        allocations <= 1,
        "local walk took {allocations} allocations"
    );
}

fn shared_label() -> Plan {
    contract::compile(
        r#"component App:
  view:
    column:
      Label()
      Label()
component Label:
  view:
    text "Reserved" visibility="hidden"
"#,
    )
    .unwrap()
}

#[test]
fn hidden_text_without_components_skips_even_a_populated_parent_cache() {
    let plan = shared_label();
    let label = plan
        .nodes
        .iter()
        .find(|n| visibility::passive_hidden_text(&plan, n))
        .unwrap();
    assert_eq!(plan.component_uses.len(), 2);
    let mut cache = ComponentCache::default();
    let shared = Mounts::<{ HIDDEN_TEXT | COMPONENTS }>::new(&plan, &mut cache);
    assert!(shared.independent(&label));
    let local = Mounts::<HIDDEN_TEXT> {
        plan: &plan,
        components: shared.components,
    };
    assert!(!local.independent(&label));
}

#[test]
fn a_single_parent_query_allocates_nothing_for_unrelated_calls_without_fills() {
    let measure = |count, slot: &str| {
        let calls = "      Other()\n".repeat(count);
        let outlet = if slot.is_empty() {
            ""
        } else {
            "      children\n"
        };
        let source = format!(
            "component App:\n  view:\n    column:\n      Label()\n      Label()\n{calls}component Label:\n  view:\n    text \"Label\" visibility=\"hidden\"\ncomponent Other:\n{slot}  view:\n    view\n{outlet}"
        );
        let plan = contract::compile(&source).unwrap();
        assert_eq!(plan.component_uses.len(), count + 2);
        assert_eq!(plan.component_slots.is_empty(), slot.is_empty());
        assert!(plan
            .component_use_frames
            .iter()
            .all(|f| f.slot_arm.is_none()));
        let label = &plan.component_uses[0];
        let arm = plan.component_def(label.def).arm;
        assert_eq!(
            plan.component_uses
                .iter()
                .filter(|u| u.def == label.def)
                .count(),
            2
        );
        let (_, bytes) = state::work_tests::allocation_work(|| {
            assert_eq!(
                ancestor_nodes(&plan, None, Some(arm)),
                [label.parent.unwrap()]
            );
        });
        let mut index = ComponentCache::default();
        let mounts = crate::Mounts::<{ u32::MAX }>::new(&plan, &mut index);
        let site = plan.nodes.iter().find(|n| n.arm == Some(arm)).unwrap();
        for indexed in [false, true] {
            assert_eq!(mounts.ancestors(&site), [label.parent.unwrap()]);
            assert_eq!(mounts.components.unwrap().calls.get().is_some(), indexed);
        }
        let mut label_index = ComponentCache::default();
        let labels = Mounts::<COMPONENTS>::new(&plan, &mut label_index);
        let (_, hidden) = state::work_tests::allocation_work(|| assert!(labels.independent(&site)));
        let repeat = state::work_tests::allocation_work(|| assert!(labels.independent(&site)));
        assert_eq!(repeat, (0, 0), "the same root repeated its parent check");
        (bytes, hidden)
    };
    let small = measure(8, "");
    for count in [8, 1024] {
        for slot in ["", "  slot\n"] {
            let bytes = measure(count, slot);
            println!(
                "parent and hidden label with {count} unrelated calls and {slot:?} allocated {bytes:?} bytes"
            );
            assert_eq!(bytes, small, "unrelated calls changed the allocation");
        }
    }
}

#[test]
fn a_menu_reads_all_child_sites_with_one_component_index() {
    let measure = |count| {
        let calls = "          Panel():\n            text \"Reserved\" visibility=\"hidden\"\n"
            .repeat(count);
        let source = format!(
            r#"routes nav:
  home "/"
component App:
  state saved = false
  action save:
    saved = true
  view:
    main:
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}`:
          header:
            button popovertarget="choices":
              text "Collections"
          column id="choices" popover="auto" role="menu":
            button role="menuitemcheckbox" aria-checked=saved press=save popovertarget="choices" popovertargetaction="hide":
              text "Lake"
{calls}component Panel:
  slot
  view:
    column:
      children
"#
        );
        let plan = contract::compile(&source).unwrap();
        assert_eq!(plan.component_uses.len(), count);
        let outlet = plan.component_slots[0].parent.unwrap();
        let (_, bytes) = state::work_tests::allocation_work(|| {
            let mut seen = BTreeSet::new();
            let mut index = ComponentCache::default();
            let mounts = crate::Mounts::<{ u32::MAX }>::new(&plan, &mut index);
            mounts.visit_child_sites(|child, parent, _| {
                if parent == outlet {
                    assert!(seen.insert(child));
                }
            });
            assert_eq!(seen.len(), count);
            let route = plan.component_uses[0].parent.unwrap();
            for child in seen {
                assert!(mounts.ancestors(&plan.node(child)).contains(&route));
            }
        });
        println!("menu with {count} fills allocated {bytes} bytes");
        bytes
    };
    let small = measure(64);
    let large = measure(4096);
    assert!(large <= 2 * 64 * small, "{small} -> {large} bytes");
}

#[test]
fn a_root_outlet_does_not_scan_sibling_calls_for_each_fill() {
    let count = 64;
    let calls = "      Panel():\n        text \"Reserved\" visibility=\"hidden\"\n".repeat(count);
    let source = format!(
        "component App:\n  view:\n    column:\n{calls}component Panel:\n  slot\n  view:\n    column:\n      children\n"
    );
    let mut plan = contract::compile(&source).unwrap();
    assert_eq!(plan.component_uses.len(), count);
    assert_eq!(plan.component_slots.len(), 1);
    plan.component_slots[0].parent = None;
    let plan = Plan::decode(&plan.encode()).unwrap();
    let mut index = ComponentCache::default();
    let mounts = Mounts::<COMPONENTS>::new(&plan, &mut index);
    let mut checked = 0;
    for node in plan.nodes.iter() {
        if visibility::passive_hidden_text(&plan, &node) {
            assert!(mounts.independent(&node));
            checked += 1;
        }
    }
    assert_eq!(checked, count);
    let visits = mounts.components.unwrap().body_visits.get();
    println!("{visits} body calls examined for {count} fills");
    assert_eq!(visits, count);
}

#[test]
fn hidden_labels_share_the_component_index_across_fills() {
    let measure = |count: usize, style: &str| {
        let calls = format!("      Panel():\n        text \"Reserved\"{style}\n").repeat(count);
        let source = format!(
            "component App:\n  view:\n    column:\n{calls}component Panel:\n  slot\n  view:\n    column:\n      children\n"
        );
        let plan = contract::compile(&source).unwrap();
        let plan = Plan::decode(&plan.encode()).unwrap();
        assert_eq!(plan.component_uses.len(), count);
        assert_eq!(plan.component_use_frames.len(), count);
        let links = Links {
            property_mask: DYNAMIC.property_mask | HIDDEN_TEXT | COMPONENTS,
            ..DYNAMIC
        };
        let (_, bytes) = state::work_tests::allocation_work(|| {
            let report = links.admit(&plan).unwrap();
            assert!(report.missing.is_empty(), "{:?}", report.missing);
        });
        bytes
    };
    let extra = |count| {
        let visible = measure(count, "");
        let hidden = measure(count, r#" visibility="hidden""#);
        println!("{count} fills allocated {visible} bytes visible and {hidden} hidden");
        hidden.saturating_sub(visible)
    };
    let small = extra(64);
    let large = extra(4096);
    assert!(large <= 2 * 64 * small, "{small} -> {large} bytes");
}

#[test]
fn repeated_outlet_checks_reuse_the_forwarding_path() {
    let calls = "      Panel():\n        text \"Reserved\" visibility=\"hidden\"\n".repeat(64);
    let plan = contract::compile(&format!(
        "component App:\n  view:\n    column:\n{calls}component Panel:\n  slot\n  view:\n    column:\n      Relay():\n        children\n      Relay():\n        text \"Footer\"\ncomponent Relay:\n  slot\n  view:\n    column:\n      children\n"
    ))
    .unwrap();
    let slot = plan
        .component_slots
        .iter()
        .find(|s| s.parent.is_none())
        .unwrap();
    let body = plan.component_def(slot.def).arm;
    assert!(plan.frame_cut(slot.arm, Some(body)).is_none());
    let calls = Calls::new(&plan);
    let resolves = || assert!(calls.carries(&plan, slot.arm, slot.def));
    resolves();
    let (_, bytes) = state::work_tests::allocation_work(|| {
        for _ in 1..64 {
            resolves();
        }
    });
    assert_eq!(bytes, 0, "each fill repeated the outlet walk");
}

#[test]
fn seeded_a_component_body_needs_a_call_to_reach_the_page() {
    let mut plan = shared_label();
    assert_eq!(plan.component_uses.len(), 2);
    plan.component_uses.clear();
    let plan = Plan::decode(&plan.encode()).unwrap();
    let site = plan.nodes.iter().position(|n| n.arm.is_some()).unwrap();
    let mut cache = ComponentCache::default();
    let mounts = Mounts::new(&plan, &mut cache);
    assert!(!mounts.can_mount_through(NodesId(site as u32), |_| true));
}

#[test]
fn seeded_a_fill_can_only_mount_through_its_own_call() {
    let plan = contract::compile(
        r#"component App:
  view:
    column:
      column:
        Panel():
          text "Inside" visibility="hidden"
      Panel():
        text "Outside"
component Panel:
  slot
  view:
    column:
      children
"#,
    )
    .unwrap();
    assert_eq!(plan.component_uses.len(), 2);
    let inside = plan
        .nodes
        .iter()
        .position(|n| visibility::passive_hidden_text(&plan, &n))
        .unwrap();
    let fill = NodesId(inside as u32);
    let outlet = plan.component_slots[0].parent.unwrap();
    let mut cache = ComponentCache::default();
    let mounts = Mounts::new(&plan, &mut cache);
    let blocked = plan.node(plan.component_uses[0].parent.unwrap());
    let outside = |n: NodesRow| n != blocked;
    assert!(mounts.can_mount_through(outlet, outside));
    assert!(!mounts.can_mount_through(fill, outside));
    assert!(mounts.can_mount_through(fill, |_| true));
    assert!(!mounts.can_mount_through(fill, |n| n.node_type != NodeType::Text as u8));
}
