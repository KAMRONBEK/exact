use exact_plan::{ActionsId, Plan, SlotsId, Value};
#[test]
fn selected_bodies_boot_and_refuse_a_foreign_body() {
    let p = contract::compile(include_str!("fixtures/state.contract")).unwrap();
    let bytes = p.encode();
    let p = Plan::decode(&bytes).unwrap();
    let links = exact_core_link::emit(&p).unwrap();
    if let Some(path) = std::env::var_os("EXACT_CORE_LINK_OUTPUT") {
        let dir = std::path::Path::new(&path);
        assert!(dir.is_dir());
        std::fs::write(dir.join("body.expr"), &links).unwrap();
        std::fs::write(dir.join("state.plan"), bytes).unwrap();
    }
    assert!(links.contains("calls::to_string"));
    assert_eq!(links, include_str!("fixtures/body.expr"));
    let mut linked = exact_core_plan::boot_selected(
        &p,
        7,
        Default::default(),
        "/",
        0.,
        include!("fixtures/body.expr").in_column(exact_core_plan::StyleColumn::Web),
    )
    .unwrap();
    linked.action(ActionsId(0), &[]).unwrap();
    assert_eq!(linked.slot(SlotsId(1)), Some(&Value::str("3")));
    assert_eq!(linked.reader().node_at(0).unwrap().text, "3");
    let other =
        contract::compile("component App\n  state n = 7\n  view\n    text n.toString()\n").unwrap();
    assert!(exact_core_plan::boot_selected(
        &other,
        7,
        Default::default(),
        "/",
        0.,
        include!("fixtures/body.expr").in_column(exact_core_plan::StyleColumn::Web)
    )
    .err()
    .unwrap()
    .contains("evaluator.body-unlinked"));
}

#[test]
fn unselected_data_refuses_a_plan_with_sources_before_boot() {
    let plan = contract::compile(include_str!("fixtures/products/source.contract")).unwrap();
    let result = exact_core_plan::boot_product::<false>(
        &plan,
        7,
        Default::default(),
        "/",
        0.,
        include!("fixtures/body.expr").in_column(exact_core_plan::StyleColumn::Web),
    );
    assert!(result
        .err()
        .is_some_and(|e| e.contains("resources.unlinked")));
}

#[test]
fn a_product_without_sources_reads_an_unissued_mutation() {
    let plan = contract::compile(
        "component App\n  mutation saved as shape string\n  view\n    text `${pending(saved)} ${failed(saved)}`\n",
    )
    .unwrap();
    let linked = exact_core_plan::boot_product::<false>(
        &plan,
        7,
        Default::default(),
        "/",
        0.,
        exact_core_link::DYNAMIC.in_column(exact_core_plan::StyleColumn::Web),
    )
    .unwrap();
    assert_eq!(linked.reader().node_at(0).unwrap().text, "false false");
}

/// A product names no opcode: its bodies are its admission of instructions. A plan with
/// an instruction its plan lacks is refused by the body it is in, where the evaluator's
/// own names admit it.
#[test]
fn a_product_admits_an_instruction_by_its_bodies_and_names_none() {
    let links = include!("fixtures/body.expr");
    // The evaluator has a step for subtraction; this product's plan has none.
    assert!(exact_core_eval::supports("Sub") && !exact_core_eval::supports("NotAnOpcode"));
    assert!(exact_plan::Opcode::ALL
        .into_iter()
        .all(|op| (links.opcodes)(&format!("{op:?}"))));
    let other = "component App\n  state n = 7\n  view\n    text (n - 1).toString()\n";
    let other = contract::compile(other).unwrap();
    assert!(exact_core_link::admit(&other).unwrap().missing.is_empty());
    let missing = links
        .in_column(exact_core_plan::StyleColumn::Web)
        .admit_linked::<false, { u32::MAX }>(&other)
        .unwrap()
        .missing;
    assert_eq!(
        missing.keys().collect::<Vec<_>>(),
        ["evaluator.body-unlinked"]
    );
    let refused = exact_core_plan::boot_selected(
        &other,
        7,
        Default::default(),
        "/",
        0.,
        links.in_column(exact_core_plan::StyleColumn::Web),
    )
    .err()
    .unwrap();
    assert!(refused.contains("evaluator.body-unlinked"), "{refused}");
}

/// A direct-slot alias and a literal text take paths that do not run the
/// evaluator; each still refuses a body the product did not link.
#[test]
fn an_alias_and_a_literal_absent_from_the_links_are_refused() {
    let fixture = include_str!("fixtures/state.contract");
    assert_eq!(fixture.matches("  action refresh:").count(), 1);
    assert_eq!(fixture.matches("  view:\n    text label\n").count(), 1);
    let alias = fixture.replace("  action refresh:", "  derive copy = n\n  action refresh:");
    let literal = fixture.replace(
        "  view:\n    text label\n",
        "  view:\n    view:\n      text label\n      text \"literal\"\n",
    );
    for source in [alias, literal] {
        let p = contract::compile(&source).unwrap();
        assert!(exact_core_link::admit(&p).unwrap().missing.is_empty());
        exact_core_link::boot(&p, 1, Default::default(), exact_core_plan::StyleColumn::Web)
            .unwrap();
        let mut links = include!("fixtures/body.expr");
        links.layout = exact_core_plan::needs_layout(&p)
            .then_some(exact_core_layout::driver_all_without_inline);
        let refused = exact_core_plan::boot_selected(
            &p,
            7,
            Default::default(),
            "/",
            0.,
            links.in_column(exact_core_plan::StyleColumn::Web),
        )
        .err()
        .unwrap();
        assert!(refused.contains("evaluator.body-unlinked"), "{refused}");
    }
}

/// Every plan selects the narrowest LLP 1186 driver it needs (block, flex, buttons, grid)
/// and lays out identically to the driver with every solver.
/// A plan whose only solver is grid selects grid alone, and a display bound to an
/// expression selects the solvers its alternatives name.
#[test]
fn plans_select_the_narrowest_delegated_driver_without_inline() {
    type Driver = exact_core::layout_seam::LayoutDriverFactory;
    let shipped: [(&str, &str, Driver); 7] = [
        (
            include_str!("fixtures/products/flex.contract"),
            "exact_core_layout::driver_rows_without_inline",
            exact_core_layout::driver_rows_without_inline,
        ),
        (
            include_str!("fixtures/products/grid.contract"),
            "exact_core_layout::driver_grid_without_inline",
            exact_core_layout::driver_grid_without_inline,
        ),
        (
            include_str!("fixtures/products/scroll.contract"),
            "exact_core_layout::driver_block_without_inline",
            exact_core_layout::driver_block_without_inline,
        ),
        (
            include_str!("fixtures/products/style.contract"),
            "exact_core_layout::driver_block_without_inline",
            exact_core_layout::driver_block_without_inline,
        ),
        (
            "component App\n  view\n    text \"Grid\" display=\"grid\"\n",
            "exact_core_layout::driver_grid_without_inline",
            exact_core_layout::driver_grid_without_inline,
        ),
        (
            "component App\n  view\n    view width=120\n      strong \"A\" display=\"inline-flex\"\n",
            "exact_core_layout::driver_inline_flex::<false, false>",
            exact_core_layout::driver_inline_flex::<false, false>,
        ),
        // A paragraph measures its runs together, even when a run names a grid.
        (
            include_str!("fixtures/products/textgrid.contract"),
            "exact_core_layout::driver_block_without_inline",
            exact_core_layout::driver_block_without_inline,
        ),
    ];
    for (source, expected, driver) in shipped {
        let p = contract::compile(source).unwrap();
        let p = Plan::decode(&p.encode()).unwrap();
        let links = exact_core_link::emit(&p).unwrap();
        assert!(links.contains(expected), "{source}: {links}");
        let frames = |layout: Driver| {
            let mut links = exact_core_link::DYNAMIC;
            links.layout = Some(layout);
            let session = exact_core_plan::boot_selected(
                &p,
                7,
                Default::default(),
                "/",
                0.,
                links.in_column(exact_core_plan::StyleColumn::Web),
            )
            .ok()?;
            let reader = session.reader();
            let frames = (0..).map_while(|at| reader.node_at(at));
            Some(
                frames
                    .map(|n| format!("{:?}", n.layout))
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            links.contains(exact_plan::code_links::INLINE_FLEX),
            source.contains("inline-flex")
        );
        if source.contains("inline-flex") {
            let mut updates = links.clone();
            exact_core_link::enable_plan_updates(&mut updates);
            assert!(
                updates.contains("driver_inline_flex::<false, true>")
                    && updates.contains("grid: true")
            );
        }
        let full = frames(exact_core_layout::driver_inline_flex::<true, true>).unwrap();
        assert!(
            full.iter().any(|f| f != "None"),
            "{source} lays nothing out"
        );
        assert_eq!(frames(driver), Some(full.clone()), "{expected}");
        if !expected.ends_with("driver_block_without_inline") {
            // Seed: the block driver alone refuses the flex or grid container.
            assert_ne!(
                frames(exact_core_layout::driver_block_without_inline),
                Some(full)
            );
        }
    }
}

/// A display bound to a slot whose values are `flex` and `none` names the flex solver
/// and no other, and its product binds the two keywords it can take: no guard of the
/// plan calls, so the links select nothing of the admission table's `guards` block.
#[test]
fn a_display_bound_to_an_expression_selects_the_solvers_its_forms_name() {
    let p = contract::compile(include_str!("fixtures/choice.contract")).unwrap();
    let p = Plan::decode(&p.encode()).unwrap();
    let forms = exact_core_plan::display_forms(&p).unwrap();
    assert_eq!(forms.into_iter().collect::<Vec<_>>(), ["flex", "none"]);
    assert_eq!(
        exact_core_link::layout_link(&p),
        "Some(exact_core_layout::driver_rows_without_inline)"
    );
    let links = exact_core_link::emit(&p).unwrap();
    for keyword in ["Flex", "None"] {
        let arm = format!("Some(Set(Display(exact_core::style_ir::Display::{keyword})))");
        assert!(links.contains(&arm), "{keyword}: {links}");
    }
    assert!(
        links.contains("bind: Some(exact_core_plan::bind_style)"),
        "{links}"
    );
    assert_eq!(exact_core_plan::guard_calls(&p), 0);
    assert!(links.contains("property_mask: 0,"), "{links}");
}

/// A flex container that may be a column takes the driver that lays one out again from the
/// layout it kept, and no other plan links it: a declared column, a direction or a display
/// bound to a value that may make one, and a list whose window makes columns of its rows.
/// The direction of a box that is no flex container, a measured leaf's among them, makes none.
#[test]
fn only_a_plan_with_a_column_selects_the_flex_driver_that_keeps_one() {
    let link = |source: &str| {
        let p = contract::compile(source).unwrap_or_else(|e| panic!("{source}: {e:?}"));
        let p = Plan::decode(&p.encode()).unwrap();
        (
            exact_core_plan::flex_columns(&p),
            exact_core_link::layout_link(&p),
        )
    };
    let rows = "Some(exact_core_layout::driver_rows_without_inline)";
    for (source, why) in ROWS {
        assert_eq!(link(source), (false, rows), "{why}");
    }
    // So the product of the plan with the marked leaf is linked as the row-only product is.
    let leaves = exact_core_link::emit(&contract::compile(ROWS[2].0).unwrap()).unwrap();
    assert_eq!(leaves, include_str!("fixtures/products/flex.expr"));
    for (column, why) in COLUMNS {
        let (may_be_a_column, selected) = link(column);
        assert!(may_be_a_column, "{why}");
        // A display of any value links every solver.
        let flex = if why == "a column of any display" {
            "Some(exact_core_layout::driver_inline_flex::<true, true>)"
        } else {
            "Some(exact_core_layout::driver_flex_without_inline)"
        };
        assert_eq!(selected, flex, "{why}");
    }
}

/// Sources whose every flex container is a row, whatever direction their other boxes declare.
const ROWS: [(&str, &str); 4] = [
    (
        include_str!("fixtures/products/flex.contract"),
        "a declared row",
    ),
    (
        "component App\n  view\n    row width=100\n      text \"a\" flex-direction=\"column\"\n",
        "a text's direction",
    ),
    (
        include_str!("fixtures/products/leaves.contract"),
        "a measured leaf's display and direction",
    ),
    (
        "component App\n  view\n    view flex-direction=\"column\"\n      row width=100\n        view height=10\n",
        "a block's direction",
    ),
];

/// Sources no row-only plan is: each has one container that may be a column.
const COLUMNS: [(&str, &str); 6] = [
    (
        "component App\n  view\n    row\n      text \"Leaf\" display=\"flex\" flex-direction=\"column\"\n",
        "a text that lays its words out in a column",
    ),
    (
        "component App\n  view\n    column width=100\n      view height=10\n",
        "a declared column",
    ),
    (
        "component App\n  state way = \"row\"\n  action turn\n    way = \"column\"\n  view\n    view display=\"flex\" flex-direction=way width=100\n      view height=10\n",
        "a direction that may be a column",
    ),
    (
        "component App\n  state way = \"flex\"\n  action turn\n    way = \"block\"\n  view\n    view\n      row width=100\n        view height=10\n      view display=way flex-direction=\"column\" width=100\n        view height=10\n",
        "a column that may be flex",
    ),
    (
        "component App\n  state way = \"\"\n  action turn(v: string)\n    way = v\n  view\n    view\n      row width=100\n        view height=10\n      view display=way flex-direction=\"column\" width=100\n        view height=10\n",
        "a column of any display",
    ),
    (
        "component App\n  state count = 4\n  view\n    list listStyle=\"none\" virtualized=true estimated-item-height=24 height=96 width=120\n      for n in range(count) key=n\n        view height=24\n",
        "a window that makes columns of its rows",
    ),
];

fn generated_mask(p: &Plan) -> u32 {
    let links = exact_core_link::emit(p).unwrap();
    property_mask(&links)
}

fn property_mask(links: &str) -> u32 {
    links
        .lines()
        .find_map(|line| {
            let mask = line.trim().strip_prefix("property_mask: ")?;
            mask.strip_suffix(',')?.parse().ok()
        })
        .unwrap_or_else(|| panic!("{links}"))
}

#[test]
fn scroll_actions_and_hidden_text_select_independent_links() {
    use exact_core_plan::{HIDDEN_TEXT, SCROLL_ACTIONS};
    for (scroll, callback) in [
        (false, ""),
        (true, " scroll=moved"),
        (true, " scrollend=settled"),
        (true, " scrolldragstart=settled"),
        (true, " scrolldragend=settled"),
    ] {
        for (hidden, visibility) in [(false, ""), (true, r#" visibility="hidden""#)] {
            for wrapper in ["", "view height=200\n        "] {
                let source = format!(
                    r#"component App
  state y = 0
  action moved(x: number, v: number, e: ScrollEvent)
    y = v
  action settled
    y = 1
  view
    scroll height=100{callback}
      {wrapper}text "Label"{visibility}
"#
                );
                let plan = contract::compile(&source).unwrap();
                let mask = if callback.contains("scrolldrag") {
                    assert!(
                        exact_core_link::emit_uikit(&plan, false, false, false, false).is_err()
                    );
                    property_mask(
                        &exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap(),
                    )
                } else {
                    generated_mask(&plan)
                };
                assert_eq!(
                    (mask & SCROLL_ACTIONS != 0, mask & HIDDEN_TEXT != 0),
                    (scroll, hidden),
                    "{source}"
                );
            }
        }
    }
}

#[test]
fn only_a_virtualized_list_selects_the_window_runtime() {
    use exact_core_plan::{LISTS, WINDOWS};
    let positive = contract::compile(COLUMNS.last().unwrap().0).unwrap();
    let apps = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps");
    for (app, expected) in [("hello", 0), ("notes", 0)] {
        let plan = contract::compile_path(&apps.join(app).join("app.contract")).unwrap();
        assert_eq!(generated_mask(&plan) & (LISTS | WINDOWS), expected, "{app}");
    }
    assert_eq!(
        generated_mask(&positive) & (LISTS | WINDOWS),
        LISTS | WINDOWS
    );
    let plain = exact_core_link::emit(&positive).unwrap();
    assert!(plain.contains("exact_core_plan::keyed_regions_with::"));
    assert!(!plain.contains("exact_core_plan::tab_regions_"));
    const EAGER: exact_core_plan::Links = exact_core_plan::Links {
        property_mask: exact_core_link::DYNAMIC.property_mask & !WINDOWS,
        ..exact_core_link::DYNAMIC
    };
    let unlinked = EAGER.admit(&positive).unwrap();
    assert_eq!(unlinked.missing.get("list.window-unlinked"), Some(&1));
    let reason =
        exact_core_plan::require_supported::<{ EAGER.selection() }>(&unlinked).unwrap_err();
    assert!(
        reason.contains("Regenerate the product links with the virtual-window entry"),
        "{reason}"
    );
    for source in [
        r#"component App
  state count = 4
  action add
    count = count + 1
  view
    list width=120 height=96
      for n in range(count) key=n
        view height=24 testId=`row-${n}`
"#,
        r#"component App
  state count = 4
  action add
    count = count + 1
  view
    row
      list height=96
        for n in range(count) key=n
          view min-width=120 height=24 testId=`row-${n}`
"#,
    ] {
        let eager = contract::compile(source).unwrap();
        assert_eq!(generated_mask(&eager) & (LISTS | WINDOWS), LISTS);
        let mut session = exact_core_plan::boot_linked::<false, { EAGER.selection() }>(
            &eager,
            1,
            Default::default(),
            "/",
            0.,
            EAGER.in_column(exact_core_plan::StyleColumn::Web),
        )
        .unwrap();
        let first = session.target("row-0").unwrap();
        assert!(session.target("row-4").is_none());
        session.action(exact_plan::ActionsId(0), &[]).unwrap();
        assert_eq!(session.target("row-0"), Some(first));
        assert!(session.target("row-4").is_some());
    }
}

/// The links hold the navigation choices of the plan they are emitted for: the tabs' bit
/// where a route is a tab, and the bar's where a node sets a navigation key, with a bar mode
/// or scroller or without. A plan with neither is emitted with no bit.
#[test]
fn the_links_hold_the_navigation_choices_of_their_plan() {
    let (tabs, bar) = (exact_core_plan::TABS, exact_core_plan::NATIVE_BAR);
    let mask = |source: &str| {
        let p = contract::compile(source).unwrap_or_else(|e| panic!("{source}: {e:?}"));
        generated_mask(&Plan::decode(&p.encode()).unwrap()) & (tabs | bar)
    };
    let routed = |tab: &str, key: &str| {
        format!("routes nav\n  {tab}home \"/\"\n  {tab}cart \"/cart\"\n  notfound\ncomponent App\n  view\n    main{key}\n      text top(nav).url\n")
    };
    let key = " navigationKey=`${top(nav).id}`";
    assert_eq!(mask(&routed("", "")), 0);
    assert_eq!(mask(&routed("tab ", "")), tabs);
    assert_eq!(mask(&routed("", key)), bar);
    assert_eq!(mask(&routed("tab ", key)), tabs | bar);
    for set in ["", " navigationBar=\"none\"", " navigationScroll=\"body\""] {
        let page = format!(
            "component App\n  view\n    main navigationBack=\"back\"\n      view navigationKey=\"1\"{set}\n        scroll id=\"body\" height=40\n"
        );
        assert_eq!(mask(&page), bar, "{set}");
    }
    let plain = "component App\n  view\n    main\n      scroll id=\"body\" height=40\n";
    assert_eq!(mask(plain), 0);
}

/// Unlinked layout (`layout: None`) refuses any plan with nodes.
#[test]
fn unlinked_layout_refuses_any_plan_with_nodes() {
    let p = contract::compile(include_str!("fixtures/products/style.contract")).unwrap();
    let p = Plan::decode(&p.encode()).unwrap();
    let links = exact_core_plan::Links {
        layout: None,
        ..exact_core_link::DYNAMIC
    };
    let missing = links.admit(&p).unwrap().missing;
    assert_eq!(
        missing.get("layout.container-unlinked"),
        Some(&1),
        "{missing:?}"
    );
}

/// Kept rows are selected by a keyed region alone.
#[test]
fn only_a_keyed_plan_selects_kept_rows() {
    let cases = [
        (
            "branch",
            include_str!("fixtures/products/branch.contract"),
            include_str!("fixtures/products/branch.expr"),
            false,
        ),
        (
            "keyed",
            include_str!("fixtures/products/keyed.contract"),
            include_str!("fixtures/products/keyed.expr"),
            true,
        ),
        (
            "textgrid",
            include_str!("fixtures/products/textgrid.contract"),
            include_str!("fixtures/products/textgrid.expr"),
            false,
        ),
    ];
    for (name, source, fixture, keyed) in cases {
        let p = contract::compile(source).unwrap();
        let links = exact_core_link::emit(&p).unwrap();
        if let Some(dir) = std::env::var_os("EXACT_CORE_LINK_OUTPUT") {
            std::fs::write(
                std::path::Path::new(&dir).join(format!("{name}.expr")),
                &links,
            )
            .unwrap();
        }
        assert_eq!(links, fixture, "{name}: regenerate the fixture");
        assert_eq!(
            links.contains("keyed_regions_with"),
            keyed,
            "{name}: {links}"
        );
    }
    let branch = contract::compile(cases[0].1).unwrap();
    let links = include!("fixtures/products/branch.expr");
    assert!(links.regions.is_some_and(|r| r.kept.is_none()));
    let mut s = exact_core_plan::boot_selected(
        &branch,
        7,
        Default::default(),
        "/",
        0.,
        links.in_column(exact_core_plan::StyleColumn::Web),
    )
    .unwrap();
    assert_eq!(s.reader().node_at(1).unwrap().text, "shown");
    s.action(ActionsId(0), &[]).unwrap();
    assert!(s.reader().node_at(1).is_none());
    let keyed = contract::compile(cases[1].1).unwrap();
    let links = include!("fixtures/products/keyed.expr");
    assert!(links.regions.is_some_and(|r| r.kept.is_some()));
    let mut s = exact_core_plan::boot_selected(
        &keyed,
        7,
        Default::default(),
        "/",
        0.,
        links.in_column(exact_core_plan::StyleColumn::Web),
    )
    .unwrap();
    s.action(ActionsId(0), &[]).unwrap();
    let reader = s.reader();
    assert!((0..4).any(|i| reader.node_at(i).is_some_and(|n| n.text == "c")));
}

/// The carried columns' link is named by a plan that sets a carried property and by no
/// other: every product fixture without one emits none, and a product built without the
/// link refuses the plan before boot.
#[test]
fn only_a_plan_with_a_carried_property_selects_the_columns() {
    let carried = include_str!("fixtures/products/carried.contract");
    let p = contract::compile(carried).unwrap();
    let links = exact_core_link::emit(&p).unwrap();
    if let Some(dir) = std::env::var_os("EXACT_CORE_LINK_OUTPUT") {
        std::fs::write(std::path::Path::new(&dir).join("carried.expr"), &links).unwrap();
    }
    assert_eq!(
        links,
        include_str!("fixtures/products/carried.expr"),
        "regenerate the fixture"
    );
    assert!(links.contains("columns: Some(&exact_core_plan::COLUMNS)"));
    for (name, source) in [
        ("state", include_str!("fixtures/state.contract")),
        ("colour", include_str!("fixtures/colour.contract")),
        ("branch", include_str!("fixtures/products/branch.contract")),
        ("fetch", include_str!("fixtures/products/fetch.contract")),
        ("field", include_str!("fixtures/products/field.contract")),
        ("flex", include_str!("fixtures/products/flex.contract")),
        ("grid", include_str!("fixtures/products/grid.contract")),
        ("keyed", include_str!("fixtures/products/keyed.contract")),
        ("link", include_str!("fixtures/products/link.contract")),
        ("scroll", include_str!("fixtures/products/scroll.contract")),
        ("source", include_str!("fixtures/products/source.contract")),
        ("style", include_str!("fixtures/products/style.contract")),
        (
            "textgrid",
            include_str!("fixtures/products/textgrid.contract"),
        ),
    ] {
        let plan = contract::compile(source).unwrap();
        let emitted = exact_core_link::emit(&plan).unwrap();
        assert!(emitted.contains("columns: None"), "{name}: {emitted}");
    }
    // The product's own links boot the plan and hold the bound column.
    let links =
        include!("fixtures/products/carried.expr").in_column(exact_core_plan::StyleColumn::Web);
    let mut s = exact_core_plan::boot_selected(&p, 7, Default::default(), "/", 0., links).unwrap();
    let held = |s: &exact_core_plan::Session| {
        let node = s.reader().node_at(1).unwrap();
        format!("{:?}", node.properties.carried().unwrap().rows())
    };
    let before = held(&s);
    s.action(ActionsId(0), &[]).unwrap();
    assert_ne!(held(&s), before);
    // Without the link the plan is refused by its key.
    let unlinked = exact_core_plan::Links {
        columns: None,
        ..links
    };
    let missing: Vec<_> = unlinked.admit(&p).unwrap().missing.into_keys().collect();
    assert_eq!(
        missing,
        ["prop.accessibilityBusy", "prop.accessibilityKeyShortcuts"]
    );
    assert!(exact_core_plan::boot_selected(&p, 7, Default::default(), "/", 0., unlinked).is_err());
}

/// A navigation tab's panel in a plan that sets no carried property is admitted as it was
/// before the columns: the product is emitted with no column link, boots and mounts the
/// panel. The same panel beside a carried property is emitted with the panel link, and no
/// tablist naming it, is made at boot; a column link without the panels refuses it by its
/// key.
#[test]
fn a_tab_panel_without_a_carried_property_is_emitted_and_mounts() {
    let panel = |carried: &str| {
        let source = format!("component App\n  view\n    view navigationKey=\"k\" navigationBack=\"back\"\n      view role=\"tabpanel\"{carried}\n        text \"panel\"\n");
        contract::compile(&source).unwrap()
    };
    let shown = |s: &exact_core_plan::Session| {
        let reader = s.reader();
        (0..reader.len()).any(|i| reader.node_at(i).is_some_and(|n| n.text == "panel"))
    };
    let plain = panel("");
    assert!(!exact_core_plan::needs_columns(&plain));
    let missing = exact_core_link::admit(&plain).unwrap().missing;
    assert!(missing.is_empty(), "{missing:?}");
    let links = exact_core_link::emit(&plain).unwrap();
    assert!(links.contains("columns: None"), "{links}");
    let links = exact_core_plan::Links {
        columns: None,
        ..exact_core_link::DYNAMIC.in_column(exact_core_plan::StyleColumn::Web)
    };
    let s = exact_core_plan::boot_selected(&plain, 7, Default::default(), "/", 0., links).unwrap();
    assert!(shown(&s));
    let carried = panel(" aria-busy=true");
    assert!(exact_core_plan::needs_columns(&carried));
    let missing = exact_core_link::admit(&carried).unwrap().missing;
    assert!(missing.is_empty(), "{missing:?}");
    let emitted = exact_core_link::emit(&carried).unwrap();
    assert!(
        emitted.contains("columns: Some(&exact_core_plan::TAB_COLUMNS)"),
        "{emitted}"
    );
    let links = exact_core_link::DYNAMIC.in_column(exact_core_plan::StyleColumn::Web);
    let s =
        exact_core_plan::boot_selected(&carried, 7, Default::default(), "/", 0., links).unwrap();
    assert!(shown(&s));
    let unlinked = exact_core_plan::Links {
        columns: Some(&exact_core_plan::COLUMNS),
        ..links
    };
    let missing = unlinked.admit(&carried).unwrap().missing;
    let keys: Vec<_> = missing.keys().map(String::as_str).collect();
    assert_eq!(keys, ["navigation.tab-panel"]);
    assert!(
        exact_core_plan::boot_selected(&carried, 7, Default::default(), "/", 0., unlinked).is_err()
    );
}

#[test]
fn data_roots_follow_the_instructions_the_plan_can_run() {
    let inputs = [
        (
            "source",
            include_str!("fixtures/products/source.contract"),
            "READS",
        ),
        (
            "fetch",
            include_str!("fixtures/products/fetch.contract"),
            "READS",
        ),
        (
            "send",
            include_str!("fixtures/products/send.contract"),
            "CALL_SENDS",
        ),
    ];
    for (name, source, root) in inputs.into_iter().chain([(
        "queued",
        include_str!("fixtures/products/queued.contract"),
        "SCHEDULED_HTTP_SENDS",
    )]) {
        let p = contract::compile(source).unwrap();
        let links = exact_core_link::emit(&p).unwrap();
        assert!(links.contains(&format!("data: Some(exact_core_plan::{root})")));
        if let Some(dir) = std::env::var_os("EXACT_CORE_LINK_OUTPUT") {
            std::fs::write(
                std::path::Path::new(&dir).join(format!("{name}.expr")),
                links,
            )
            .unwrap();
        }
    }
    let source = format!(
        "source read(n: number) as shape number\n  url \"https://source.example/answer\"\n\n{}",
        inputs[2].1
    );
    let http = exact_core_link::emit(&contract::compile(&source).unwrap()).unwrap();
    assert!(http.contains("data: Some(exact_core_plan::HTTP_SENDS)"));
}

#[test]
fn an_incompatible_data_link_refuses_a_send_before_the_action_can_run() {
    let plain = include_str!("fixtures/products/send.contract");
    let queued = include_str!("fixtures/products/queued.contract");
    for (source, link, key) in [
        (plain, exact_core_plan::READS, "send.unlinked"),
        (plain, exact_core_plan::HTTP_SENDS, "send.call-unlinked"),
        (
            queued,
            exact_core_plan::HTTP_SENDS,
            "send.schedule-unlinked",
        ),
    ] {
        let plan = contract::compile(source).unwrap();
        let links = exact_core_plan::Links {
            data: Some(link),
            ..exact_core_link::DYNAMIC.in_column(exact_core_plan::StyleColumn::Web)
        };
        let result = exact_core_plan::boot_selected(&plan, 7, Default::default(), "/", 0., links);
        assert!(
            result.err().as_deref().is_some_and(|s| s.contains(key)),
            "{key}"
        );
    }
}

#[test]
fn a_send_refuses_a_mismatched_wire_signature() {
    let plan = contract::compile(include_str!("fixtures/products/send.contract")).unwrap();
    let wrong = plan.slots[0].ty;
    assert_ne!(plan.sources[0].ty, wrong);
    for change_result in [true, false] {
        let mut p = plan.clone();
        if change_result {
            p.sources[0].ty = wrong;
        } else {
            p.sources[0].params.len = 0;
        }
        p.validate().unwrap();
        let missing = exact_core_link::admit(&p).unwrap().missing;
        assert_eq!(missing.get("send.signature"), Some(&1), "{missing:?}");
    }
}

#[path = "selected/resources.rs"]
mod resources;

/// The links of `fixtures/delivered.contract`, whose region's subject is a resource read
/// whole and whose key is its index, with the subject and the key named beside it.
const DELIVERED: exact_core_plan::Links = include!("fixtures/delivered.expr");

/// The texts of the rows a plan shows after each of two lists is delivered, under `links`.
fn delivered_rows(
    plan: &Plan,
    links: exact_core_plan::Links,
    lists: [&str; 2],
) -> Result<Vec<String>, String> {
    let links = links.in_column(exact_core_plan::StyleColumn::Web);
    let mut s = exact_core_plan::boot_linked::<true, { DELIVERED.selection() }>(
        plan,
        7,
        Default::default(),
        "/",
        0.,
        links,
    )?;
    for (turn, list) in lists.into_iter().enumerate() {
        if turn > 0 {
            s.action(ActionsId(0), &[]).unwrap();
        }
        let cap = s.take_http().pop().expect("a request").capability;
        let list = s.decode_http(cap, list.as_bytes());
        s.settle_answer(cap, list).unwrap();
        while let Some(revision) = s.take_revision() {
            s.acknowledge(revision.epoch).unwrap();
        }
    }
    let reader = s.reader();
    let rows = reader.child_order(s.target("rows").unwrap());
    let text = |at| reader.get(rows.get(at).unwrap()).unwrap().text.try_string();
    Ok((0..rows.len()).map(|at| text(at).unwrap()).collect())
}

/// A product's links name its delivered regions by number, with the subject and the key each
/// has in the product's plan. A plan loaded later by the same links whose region of that
/// number has another is refused by name, though each of its bodies is linked: matching at
/// places would keep a row its own subject leaves out. One with no region is admitted, and so
/// is the product's own. Seed: the same links without that check show the stale row.
#[test]
fn a_delivered_region_of_another_subject_or_key_is_refused() {
    let source = include_str!("fixtures/delivered.contract");
    let compiled = |source: &str| {
        let plan = contract::compile(source).unwrap();
        Plan::decode(&plan.encode()).unwrap()
    };
    let own = compiled(source);
    assert_eq!(exact_core_plan::delivered_regions(&own), [(0, 0)]);
    let lists = ["[1]", "[-1]"];
    let header = "for x, i in xs key=i";
    assert_eq!(source.matches(header).count(), 1);
    let filtered = source.replace(header, "for x, i in xs.filter(x => x > 0) key=i");
    let keyed = source.replace(header, "for x, i in xs key=`${x}`");
    let refusal = "regions.delivered-unlinked";
    for (name, other, rows) in [("subject", &filtered, vec![]), ("key", &keyed, vec!["-1"])] {
        match delivered_rows(&compiled(other), DELIVERED, lists) {
            Err(refused) => assert!(refused.contains(refusal), "{name}: {refused}"),
            Ok(shown) => {
                assert_eq!(shown, rows, "{name}: the rows shown");
                panic!("{name}: the plan is not refused");
            }
        }
    }
    assert_eq!(delivered_rows(&own, DELIVERED, lists).unwrap(), ["-1"]);
    let links = exact_core_link::emit(&own).unwrap();
    assert_eq!(links, include_str!("fixtures/delivered.expr"));
    let (head, rows) = source.split_once("        for x").unwrap();
    assert!(rows.ends_with("text `${x}`\n"));
    let none = compiled(&format!("{head}        text `${{positive.length}}`\n"));
    assert!(none.regions.is_empty());
    assert_eq!(delivered_rows(&none, DELIVERED, lists).unwrap(), ["0"]);
    // A region the plan does not have is matched nowhere.
    assert!(exact_core_plan::delivered_interval(&own, &[(1, &[], &[])]).is_some());
    // Seed: the interval of any plan's regions, which checks none of them.
    let regions = DELIVERED.regions.unwrap();
    let unchecked = exact_core_plan::Links {
        regions: Some(exact_core_plan::RegionLinks {
            interval: exact_core_plan::KEYED_REGIONS.interval,
            ..regions
        }),
        ..DELIVERED
    };
    let stale = delivered_rows(&compiled(&filtered), unchecked, lists).unwrap();
    assert_eq!(stale, ["-1"], "the seed shows the stale row");
}

#[path = "selected/bodies.rs"]
mod bodies;
#[path = "selected/delivered.rs"]
mod delivered;
#[path = "selected/layout.rs"]
mod layout;

#[test]
fn a_game_permission_links_the_send_and_its_host_completion() {
    let plan = contract::compile(
        r#"component App:
  mutation answer as shape string
  action allow:
    send answer = requestPermission("accelerometer", "world")
  view:
    canvas surface=world() width=80 height=48:
      button "Shake" press=allow
      text answer ?? "waiting"
"#,
    )
    .unwrap();
    let links = exact_core_link::emit_android(&plan).unwrap();
    assert_ne!(property_mask(&links) & exact_core_plan::HOST_COMMANDS, 0);
    assert!(links.contains("data: Some(exact_core_plan::CALL_SENDS)"));
}

#[test]
fn each_model_call_links_the_send_and_its_host_completion() {
    for call in [
        r#"loadModel("world", "stage", "https://example.org/fox.model")"#,
        r#"unloadModel("world", "stage")"#,
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  mutation model as shape LoadedModel
  action change:
    send model = {call}
  view:
    column:
      canvas surface=world() width=80 height=48
      button "Change" press=change
"#
        ))
        .unwrap();
        for links in [
            exact_core_link::emit_android(&plan).unwrap(),
            exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap(),
            exact_core_link::emit_appkit(&plan, false, false, true, false).unwrap(),
        ] {
            assert_ne!(
                property_mask(&links) & exact_core_plan::HOST_COMMANDS,
                0,
                "{call}"
            );
            assert!(
                links.contains("data: Some(exact_core_plan::CALL_SENDS)"),
                "{call}"
            );
        }
    }
}

#[path = "../../../plan/build/product.rs"]
#[allow(dead_code)]
mod plan_product;

#[test]
fn kept_mutation_rows_select_only_their_product_reader() {
    let plain = contract::compile("component App:\n  view:\n    text \"Ready\"\n").unwrap();
    let kept = contract::compile(
        "component App:\n  mutation saved as shape string keep 1s\n  view:\n    text \"Ready\"\n",
    )
    .unwrap();
    for (plan, expected) in [(&plain, false), (&kept, true)] {
        let links = exact_core_link::emit(plan).unwrap();
        assert_eq!(
            plan_product::Selection::fixed(&links).kept_mutations,
            expected
        );
    }
}

#[test]
fn plan_updates_keep_inline_layout_only_where_linked() {
    for display in ["block", "flex", "inline-flex"] {
        let source = format!("component App:\n  view:\n    view:\n      text \"A\" display=\"{display}\"\n      button \"B\" appearance=\"none\"\n");
        let plan = contract::compile(&source).unwrap();
        let mut links = exact_core_link::emit(&plan).unwrap();
        assert!(links.contains("buttons: true"));
        exact_core_link::enable_plan_updates(&mut links);
        let inline = display == "inline-flex";
        assert_eq!(
            exact_core_link::archive_code(&plan).links(exact_plan::code_links::INLINE_FLEX),
            inline,
            "{display}"
        );
        assert_eq!(
            links.contains(exact_plan::code_links::INLINE_FLEX),
            inline,
            "{display}"
        );
        assert_eq!(links.contains("driver_inline_flex"), inline, "{display}");
    }
}
