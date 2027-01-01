use super::*;

/// A dictionary of distinct bindings answers a feature query as the flat table does,
/// wherever the one binding with the feature stands.
#[test]
fn feature_queries_answer_alike_for_shared_and_flat_bindings() {
    use crate::native_tables::selection_for_native;
    let queries = |p: &Plan| {
        (
            crate::uses_text_selection(p),
            crate::measures_typography(p),
            crate::unread_rows(p),
            crate::grid_style_links(p),
            selection_for_native(p, true),
        )
    };
    for feature in [
        "user-select=\"text\"",
        "letter-spacing=2",
        "grid-template-columns=\"1fr 1fr\"",
        "width=8",
    ] {
        let mut expected = None;
        for at in [0, 199] {
            let mut source = String::from("component App\n  view\n    view\n");
            for i in 0..200 {
                let row = if i == at { feature } else { "height=8" };
                source.push_str(&format!("      view {row}\n"));
            }
            let bytes = contract::compile(&source).unwrap().encode();
            let shared = Plan::decode(&bytes).unwrap();
            assert!(shared.bindings.fact_slots().0 < shared.bindings.len());
            let mut flat = shared.clone();
            flat.bindings.to_mut();
            assert_eq!(flat.bindings.fact_slots().0, flat.bindings.len());
            let expected = *expected.get_or_insert_with(|| queries(&flat));
            assert_eq!(queries(&flat), expected, "flat, {feature} at {at}");
            assert_eq!(queries(&shared), expected, "shared, {feature} at {at}");
        }
    }
}

#[test]
fn inspection_keeps_solver_caption_and_binding_refusals_in_wire_order() {
    let plan = contract::compile(
        r#"component App:
  state on = true
  state axis = "auto"
  view:
    view display="flex" direction="rtl":
      view display="grid" grid-template-columns="1fr"
      button -exact-press-haptic="selection":
        text "Save" text-align="start"
      view overflow-x=axis overflow-y="hidden"
      view direction=(on ? "rtl" : "ltr"):
        button "Next"
"#,
    )
    .unwrap();
    let links = Links {
        product: Some(&Product {
            flex: false,
            grid: false,
            buttons: true,
            bound_edges: &[],
        }),
        ..DYNAMIC
    };
    let mut sites = Vec::new();
    let report = links
        .admit_on(AdmissionHost::AppKit, &plan, |at, key| {
            sites.push((at, key.to_owned()));
        })
        .unwrap();
    use exact_plan::{BindingsId, NodesId};
    use AdmissionSite::{Binding, NodeBinding};
    assert_eq!(
        report.missing,
        [
            ("layout.solver.flex", 1),
            ("layout.solver.grid", 1),
            ("style-binding.computed", 1),
        ]
        .into_iter()
        .map(|(key, n)| (key.to_owned(), n))
        .collect()
    );
    let mut expected: Vec<_> = [4, 5, 6, 15, 16, 17]
        .map(|i| (Binding(BindingsId(i)), "style-binding.implied".to_owned()))
        .into();
    expected.push((
        NodeBinding(NodesId(4), BindingsId(12)),
        "style-binding.computed".to_owned(),
    ));
    assert_eq!(sites, expected);
}

#[test]
fn deferred_overflow_reports_once_per_used_wire_binding_across_pages() {
    let mut plan = contract::compile(
        r#"component App:
  state axis = "auto"
  view:
    view overflow-x=axis
"#,
    )
    .unwrap();
    let row = plan.binding(exact_plan::BindingsId(0));
    let page = inspection::PAGE as u32;
    plan.bindings.to_mut().resize(inspection::PAGE + 1, row);
    let mut node = plan.node(exact_plan::NodesId(0));
    for i in [page, 0, page - 1, page] {
        node.bindings.start = i;
        plan.nodes.to_mut().push(node);
    }
    let mut sites = Vec::new();
    let links = Links {
        styles: None,
        ..DYNAMIC
    };
    let report = links
        .admit_with_binding_sites(&plan, |id, key| sites.push((id.0, key.to_owned())))
        .unwrap();
    let key = "style-binding.computed";
    assert_eq!(sites, [0, page, page - 1].map(|i| (i, key.to_owned())));
    assert_eq!(report.missing, [(key.to_owned(), 3)].into());
}

#[test]
fn repeated_caption_styles_keep_the_same_verdict_across_binding_pages() {
    let mut plan = contract::compile(
        r#"component App:
  view:
    view direction="rtl" display="flex":
      button:
        text "First" text-align="center"
      view display="grid" grid-template-columns="1fr" text-align="start"
      button:
        text "Last" text-align="center"
"#,
    )
    .unwrap();
    let verdict = |plan: &Plan| {
        let mut sites = Vec::new();
        let report = DYNAMIC
            .admit_on(AdmissionHost::AppKit, plan, |site, key| {
                sites.push((site, key.to_owned()));
            })
            .unwrap();
        assert!(report.missing.is_empty(), "{:?}", report.missing);
        (report.used, sites)
    };
    // The same declarations can be referenced on either side of a page boundary.
    let last = plan.nodes.len() - 1;
    let span = plan.nodes.to_mut()[last].bindings;
    let rows: Vec<_> = span.iter().map(|id| plan.binding(id)).collect();
    assert!(rows.len() >= 2);
    let (_, before) = state::work_tests::allocation_work(|| {
        verdict(&plan);
    });
    let initial = plan.bindings.len();
    plan.bindings.to_mut().resize(inspection::PAGE - 1, rows[0]);
    plan.bindings.to_mut().extend(rows);
    let within = verdict(&plan);
    plan.nodes.to_mut()[last].bindings.start = (inspection::PAGE - 1) as u32;
    let (_, after) = state::work_tests::allocation_work(|| {
        assert_eq!(within, verdict(&plan));
    });
    let additional = plan.bindings.len() - initial;
    println!("admission allocated {before} then {after} bytes with {additional} extra bindings");
    // Allow two bytes per index and two more on average for page headers and results.
    assert!(
        after <= before + 4 * additional,
        "{before} -> {after} bytes"
    );
}

#[test]
fn repeated_boxes_replay_gaps_and_distinguish_nested_images() {
    use exact_plan::{BindingKind, NodesId};
    use vocab::StyleId;

    let mut source = String::from(
        r##"component App:
  state open = false
  state show = true
  state dir = "rtl"
  view:
    view display="flex" flex-direction="column":
"##,
    );
    for i in 0..130 {
        source.push_str(&format!(
            r##"      view padding=8 background-color="#ffffff":
        text "item-{i}" color="#111827"
"##
        ));
    }
    source.push_str(
        r##"      image "a.png" width=16 height=16
      view:
        image "b.png" width=16 height=16
        image "c.png" width=16 height=16
      view border-width=2 border-color="#112233"
      view border-width=2
      view direction=dir:
        button "Go"
      if open:
        view display=(show ? "flex" : "none"):
          text "arm-a"
      if !open:
        view display=(show ? "flex" : "none"):
          text "arm-b"
"##,
    );
    let mut plan = contract::compile(&source).unwrap();
    assert!(plan.nodes.len() >= 128);

    // Reuse a computed expression to give two boxes the same invalid declarations.
    let mut dup_row = plan
        .bindings
        .iter()
        .find(|b| b.kind == BindingKind::Style && b.id == StyleId::Direction as u16)
        .unwrap();
    dup_row.id = StyleId::Width as u16;
    let dup_start = plan.bindings.len() as u32;
    plan.bindings.to_mut().extend([dup_row; 2]);
    let mut dup_node = plan.node(NodesId(1));
    dup_node.bindings.start = dup_start;
    dup_node.bindings.len = 2;
    plan.nodes.to_mut().extend([dup_node; 2]);

    let encoded = plan.encode();
    let decoded = Plan::decode(&encoded).unwrap();
    let report = DYNAMIC
        .admit_on(AdmissionHost::AppKit, &decoded, |_, _| {})
        .unwrap();
    assert_eq!(
        report.used.get("style-binding.duplicate-computed"),
        Some(&2),
        "cached BoxStyle gap must be replayed on every matching node"
    );
    assert_eq!(
        report.used.get("layout.image-paint-order"),
        Some(&2),
        "direct vs nested image distinction and cached gap replay must be preserved"
    );
    assert_eq!(
        report.used.get("node.Text"),
        Some(&133),
        "all 130 distinct text literals plus button caption and 2 arm texts must be counted"
    );
}

/// Every host reads the direction that a control has now, so a language can change while the
/// app runs. The look of a control is chosen when it mounts.
#[test]
fn every_host_admits_a_control_under_a_computed_direction() {
    use AdmissionHost::{AndroidCanvas, AndroidHybrid, AppKit, Gtk, Portable, UIKit};
    let compile = |direction: &str, control: &str| {
        let source = format!(
            "component App:\n  state on = true\n  view:\n    view direction={direction}:\n      {control}\n"
        );
        contract::compile(&source).unwrap()
    };
    let (fixed, computed) = (r#""rtl""#, r#"(on ? "rtl" : "ltr")"#);
    let button = r#"button "Next""#;
    // `with style` puts the direction on the button and on its caption.
    let own = compile(
        fixed,
        &format!("with style(direction={computed}):\n        {button}"),
    );
    // Contract takes only a literal `appearance`, so make a computed one from that direction.
    let mut own_appearance = own.clone();
    let is_computed = |row: &exact_plan::BindingsRow| {
        row.is_style(vocab::StyleId::Direction) && row.direct_text(&own).is_none()
    };
    for row in own_appearance.bindings.to_mut().iter_mut() {
        if is_computed(row) {
            row.id = vocab::StyleId::Appearance as u16;
        }
    }
    let admitted = [
        compile(fixed, button),
        compile(computed, button),
        compile(computed, r#"button "Next" appearance="none""#),
        compile(computed, r#"input value="" aria-label="Name""#),
        compile(
            computed,
            r#"input type="range" value=1 min=0 max=2 aria-label="Size""#,
        ),
        compile(computed, r#"progress value=0.5 aria-label="Done""#),
        own,
    ];
    for host in [AndroidCanvas, AndroidHybrid, AppKit, Gtk, Portable, UIKit] {
        let missing = |plan: &Plan| DYNAMIC.admit_on(host, plan, |_, _| {}).unwrap().missing;
        for plan in &admitted {
            assert_eq!(missing(plan), Default::default());
        }
        assert!(missing(&own_appearance).contains_key("style-binding.control-inheritance"));
    }
}

#[test]
fn a_closed_arm_reads_live_width_and_line_height_when_opened() {
    use exact_core::{
        layout_seam::Constraints,
        style_ir::{literal::Literal, StylePropId, StyleValue},
    };
    use exact_plan::{ActionsId, BindingKind, Value};
    use vocab::StyleId;

    let plan = contract::compile(
        r##"component App:
  state open = false
  state raw = "33.33%"
  state lh = 1.5
  action toggle:
    open = !open
  action setRaw(s: string):
    raw = s
  action setLh(v: number):
    lh = v
  view:
    column width=300:
      text "Header" color="#112233" testId="header"
      if open:
        column width=300:
          row width=raw height=12 testId="cold-bar"
          text "Body" line-height=lh testId="cold-text"
"##,
    )
    .unwrap();
    let encoded = plan.encode();
    let decoded = Plan::decode(&encoded).unwrap();
    let bounds = Constraints::new(400 * 64, 600 * 64);

    let admitted = state::Admitted::<true, { u32::MAX }>::new(decoded.clone(), DYNAMIC).unwrap();
    let mut session = admitted.boot(1, bounds, "/", 0.0).unwrap();
    assert!(session.target("cold-bar").is_none());

    let root = session.reader().node_at(0).unwrap().id;
    let snapshot = |session: &Session| {
        let mut bytes = Vec::new();
        let mut work = 0;
        session.canonical_encode(
            &[root],
            Default::default(),
            &mut bytes,
            &mut Vec::new(),
            &mut Vec::new(),
            &mut work,
        );
        assert!(bytes.starts_with(b"EXC1"));
        assert!(work > 0);
        bytes
    };
    let before = snapshot(&session);

    session.action(ActionsId(0), &[]).unwrap();
    let bar = session.target("cold-bar").unwrap();
    assert_eq!(
        session.core().computed_style(bar).unwrap().width,
        StyleValue::Percent(3333)
    );

    session
        .action(ActionsId(1), &[Value::str("unset")])
        .unwrap();
    assert_eq!(
        session.core().computed_style(bar).unwrap().width,
        StyleValue::Auto
    );
    session.action(ActionsId(1), &[Value::str("75%")]).unwrap();
    assert_eq!(
        session.core().computed_style(bar).unwrap().width,
        StyleValue::Percent(7500)
    );

    session.action(ActionsId(2), &[Value::Number(2.0)]).unwrap();
    let cold_text = session.target("cold-text").unwrap();
    assert_eq!(
        session
            .core()
            .computed_style(cold_text)
            .unwrap()
            .text
            .start
            .line_height(16.0),
        Some(32.0)
    );

    let after = snapshot(&session);
    assert_ne!(before, after);
    assert_eq!(after, snapshot(&session));

    let width_site = |literal| {
        decoded
            .nodes
            .iter()
            .enumerate()
            .find_map(|(i, n)| {
                let id = n.bindings.iter().find(|&id| {
                    let b = decoded.binding(id);
                    b.kind == BindingKind::Style
                        && b.id == StyleId::Width as u16
                        && code::Scan::scalar(&decoded.code_at(b.expr)).is_some() == literal
                })?;
                n.arm.is_some().then_some((i, decoded.binding(id)))
            })
            .unwrap()
    };
    let (lit_node, literal) = width_site(true);
    let (bar_node, dynamic) = width_site(false);
    let mount = |p| baked::mount_operands(&PlanRef::new(p), DYNAMIC, true).unwrap();
    let operands = mount(decoded.clone());
    let values = operands.values().unwrap();
    let read = |values: &dyn exact_core::style_ir::literal::Baked, node: usize| {
        values.get(
            Some(node as u32),
            StylePropId::WIDTH,
            true,
            Literal::Str("66.67%"),
        )
    };
    assert_eq!(read(values, lit_node), None);
    assert_eq!(read(values, bar_node), Some(StyleValue::Percent(6667)));
    assert!(values.clears(
        Some(bar_node as u32),
        StylePropId::WIDTH,
        true,
        Literal::Str("unset")
    ));

    // A later literal shadows only declarations with the same written bit.
    for (written, expected) in [(true, None), (false, Some(StyleValue::Percent(6667)))] {
        let mut p = decoded.clone();
        let start = p.bindings.len() as u32;
        p.bindings
            .to_mut()
            .extend([dynamic, exact_plan::BindingsRow { written, ..literal }]);
        let span = &mut p.nodes.to_mut()[bar_node].bindings;
        span.start = start;
        span.len = 2;
        let operands = mount(p);
        assert_eq!(read(operands.values().unwrap(), bar_node), expected);
    }
}

#[test]
fn scalar_text_admission_leaves_the_dispatch_cache_cold() {
    let mut plan = hello();
    plan.code_mut().resize(64 * 1024, 0);
    let input =
        PlanInput::decode::<{ DYNAMIC.inspection_tables::<{ u32::MAX }>() }>(&plan.encode())
            .unwrap();
    assert!(input.plan().is_code_paged());
    let admitted = Admitted::<true, { u32::MAX }>::new(input, DYNAMIC).unwrap();
    assert_eq!(admitted.used()["prop.text"], 1);
    assert_eq!(admitted.plan().code_cache_pages(), 0);
    assert!(!admitted.plan().is_code_materialized());
}

#[test]
fn closed_arm_operand_storage_is_independent_of_node_count() {
    use exact_core::style_ir::{literal::Literal, StylePropId, StyleValue};
    let measure = |n| {
        let rows = "        view width=raw\n".repeat(n);
        let plan = contract::compile(&format!(
            "component App:\n  state open = false\n  state raw = \"20%\"\n  view:\n    view:\n      if open:\n{rows}"
        ))
        .unwrap();
        // Isolate the dynamic reader from the separate paint and constant tables.
        let links = Links {
            styles: Some(&StyleUnit {
                parse: dynamic_style::parse,
                ..SCALAR_STYLES
            }),
            ..DYNAMIC
        };
        let plan = PlanRef::new(plan);
        let mut mounted = None;
        let work = state::work_tests::allocation_work(|| {
            mounted = baked::mount_operands(&plan, links, true);
        });
        let operands = mounted.unwrap();
        let values = operands.values().unwrap();
        let last = (plan.nodes.len() - 1) as u32;
        assert_eq!(
            values.get(Some(last), StylePropId::WIDTH, true, Literal::Str("75%")),
            Some(StyleValue::Percent(7500))
        );
        println!("closed nodes={n} allocations={work:?} (blocks, bytes)");
        work
    };
    assert_eq!(measure(1), measure(256));
}

#[test]
fn a_short_body_does_not_expand_a_large_paged_pool() {
    let mut plan = hello();
    plan.code_mut().resize(1024 * 1024, 0);
    let input = PlanInput::decode::<{ exact_plan::table_id::ALL_MASK }>(&plan.encode()).unwrap();
    assert!(input.plan().is_code_paged());
    let (_, bytes) = state::work_tests::allocation_work(|| {
        Admitted::<true, { u32::MAX }>::new(input, DYNAMIC).unwrap();
    });
    println!("sparse pool admission allocated {bytes} bytes");
    assert!(bytes < plan.code_len() / 2, "{bytes} bytes");
}

#[test]
fn unstyled_product_refuses_a_plain_table_before_boot() {
    let plan = contract::compile(
        "component App\n  view\n    table\n      tbody\n        tr\n          td\n            view\n",
    ).unwrap();
    let links = Links {
        styles: None,
        product: Some(&Product {
            flex: false,
            grid: false,
            buttons: false,
            bound_edges: &[],
        }),
        ..DYNAMIC
    };
    let report = links.admit_linked::<false, PROPERTY_WORDS>(&plan).unwrap();
    assert_eq!(report.missing.get("layout.solver.grid"), Some(&1));
}

#[test]
fn text_choices_do_not_allocate_style_values() {
    let plan = contract::compile(
        "component App:\n  state on = true\n  view:\n    text (on ? \"Day\" : \"Night\")\n",
    )
    .unwrap();
    let with_styles = state::work_tests::allocations(|| {
        DYNAMIC.admit(&plan).unwrap().require_supported().unwrap();
    });
    let without_styles = state::work_tests::allocations(|| {
        DYNAMIC
            .admit_linked::<true, { !BOUND_STYLE }>(&plan)
            .unwrap()
            .require_supported()
            .unwrap();
    });
    assert_eq!(with_styles, without_styles);
}

#[test]
fn a_fixed_product_names_the_reader_that_a_closed_paint_lacks() {
    let plan = contract::compile(
        "component App:\n  state on = true\n  view:\n    view background-color=(on ? \"red\" : \"blue\")\n",
    )
    .unwrap();
    let unread = StyleUnit {
        parse: |_, _, _| None,
        ..*DYNAMIC.styles.unwrap()
    };
    let links = Links {
        styles: Some(Box::leak(Box::new(unread))),
        product: Some(&Product {
            flex: false,
            grid: false,
            buttons: false,
            bound_edges: &[],
        }),
        ..DYNAMIC
    };
    let missing = links.admit(&plan).unwrap().missing;
    assert_eq!(missing.get("style.value-unlinked"), Some(&1), "{missing:?}");
}

#[test]
fn a_percent_knee_is_found_without_a_handler_and_in_text_that_the_app_puts_together() {
    for (gesture, found) in [
        (r#""swipe(both, knee=25%, commit=200)""#, true),
        (
            r#""tap(taps=2); swipe(left, resistance=0.4, knee = 25%)""#,
            true,
        ),
        (r#"(n > 1 ? "swipe(both, knee=25%)" : "swipe(both)")"#, true),
        ("`swipe(both, knee=${n}%)`", true),
        (r#""swipe(both, knee=64)""#, false),
        (r#""pan""#, false),
    ] {
        let source = format!(
            "component App:\n  state n = 0\n  action more:\n    n = n + 1\n  view:\n    column width=\"50%\" gesture={gesture}:\n      button \"25% off, knee\" press=more\n"
        );
        let plan = contract::compile(&source).unwrap();
        let found_there = crate::presentation::percent_knees(&plan);
        assert_eq!(found_there, found, "{gesture}");
    }
}

#[test]
fn a_swipe_is_found_among_the_clauses_of_a_gesture() {
    use crate::presentation::appkit_clauses;
    assert_eq!(appkit_clauses("long-press"), (false, false, true));
    assert_eq!(
        appkit_clauses("long-press(duration=0.2); pan; sequence(0, 1)"),
        (false, true, true)
    );
    for (spec, swipe, pan) in [
        ("swipe(both, knee=64)", true, false),
        ("tap(taps=2); swipe(left); exclusive(0, 1)", true, false),
        ("tap(taps=2);swipe(left)", true, false),
        ("tap(taps=2), swipe(left)", true, false),
        ("tap(taps=2), pan(x)", false, true),
        ("swipe(right); pan(y)", true, true),
        ("pan", false, true),
        ("detents(translate, 0, 300)", false, false),
        ("", false, false),
    ] {
        assert_eq!(appkit_clauses(spec), (swipe, pan, false), "{spec}");
    }
}

#[cfg(not(any(exact_core_no_std, exact_core_product)))]
#[test]
fn modal_targets_follow_literal_values_across_admission() {
    let mut links = DYNAMIC.in_column(StyleColumn::Ios);
    links.native = Some(&native_tables::NativeTables::UIKIT_TEST);
    for (target, reports) in [
        (r#""menu""#, 1),
        (r#""alias""#, 1),
        (r#""sheet""#, 0),
        (r#"on ? "sheet" : "menu""#, 0),
    ] {
        let app = format!(
            r#"component App
  state on = true
  action open
    showModal({target})
  view
    column
      button "Open" press=open
      column id="menu" popover="auto"
        text "Menu"
      dialog id="sheet" aria-label="Sheet"
        text "Sheet"
"#
        );
        let mut plan = contract::compile(&app).unwrap();
        // Give the call and the node different string IDs for the same name.
        if let Some(id) = plan.strings.iter().position(|s| s == "alias") {
            plan.strings.set(id, "menu");
        }
        let report = links.admit(&plan).unwrap();
        assert_eq!(
            report
                .missing
                .get("command.showModal.target")
                .copied()
                .unwrap_or(0),
            reports,
            "{target}"
        );
    }
}

#[test]
fn large_flat_tables_reuse_computed_styles_across_pages_and_in_closed_arms() {
    let mut plan = contract::compile(
        r#"component App:
  state open = false
  state raw = "20%"
  action resize(value: string):
    raw = value
  view:
    view:
      if open:
        view width=raw
"#,
    )
    .unwrap();
    let mut width = plan.bindings.iter().last().unwrap();
    assert!(width.is_style(vocab::StyleId::Width));
    let body = plan.code_at(width.expr).to_vec();
    let distinct = 8192;
    let mut rows = Vec::new();
    for _ in 0..distinct {
        width.expr.offset = plan.code_len() as u32;
        plan.code_mut().extend_from_slice(&body);
        rows.push(width);
    }
    // Repeat the ranges on opposite sides of the page boundary.
    let start = inspection::PAGE - distinct;
    let bindings = plan.bindings.to_mut();
    bindings.resize(start, width);
    bindings.extend_from_slice(&rows);
    bindings.extend_from_slice(&rows);
    bindings.resize(2 * inspection::PAGE, width);
    // Count each call to the style reader with the test allocator.
    const STYLES: StyleUnit = StyleUnit {
        bind: Some(|p, b, parse, at| {
            std::hint::black_box(Box::new(b.id));
            bind_painted_style(p, b, parse, at)
        }),
        ..*DYNAMIC.styles.unwrap()
    };
    let links = Links {
        styles: Some(&STYLES),
        ..DYNAMIC
    };
    let inspect = |links: Links| {
        state::work_tests::allocations(|| {
            let report = links
                .admit_on(AdmissionHost::UIKit, &plan, |_, _| {})
                .unwrap();
            assert!(report.missing.is_empty(), "{:?}", report.missing);
        })
    };
    let inspection = inspect(links) - inspect(DYNAMIC);
    // Visit the same rows as a region without asking layout to accept duplicate widths.
    plan.nodes.to_mut().last_mut().unwrap().bindings = exact_plan::BindingsRange {
        start: start as u32,
        len: (2 * distinct) as u32,
    };
    let check = |links: Links| {
        let (unit, read, column) = links.region_styles::<{ u32::MAX }>().unwrap();
        let styles = (AdmissionHost::UIKit, *unit, read, column);
        state::work_tests::allocations(|| {
            (links.regions.unwrap().shape)(&plan, Some(&styles), links.columns, &mut |_, key| {
                panic!("{key}")
            })
            .unwrap();
        })
    };
    let region = check(links) - check(DYNAMIC);
    assert!(
        (distinct..=distinct + 3).contains(&inspection) && region == distinct,
        "{inspection} inspection calls and {region} region calls for {distinct} expressions"
    );
}
