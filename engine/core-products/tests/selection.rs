//! Selected products must match the dynamic engine and refuse plans that need a missing link.
use exact_core_engine::{edits, routes, CoreEngine, HostInputs};
use exact_core_plan::{
    Links, StyleColumn, BORDERS, BOUND_STYLE, CARRIED, CONTROLS, GUARD_CALLS, HIDDEN_TEXT, LISTS,
    MOUNTED_STYLE, MUTATION_OWNERS, PROPERTY_WORDS, ROOT_FONT, SCHEDULED, STATEFUL, STYLED,
};
use exact_engine_api::*;
use exact_plan::Plan;
use exact_scene::Snapshot;

#[path = "support/android_cases.rs"]
mod android_cases;
#[path = "support/borders.rs"]
mod borders;
#[path = "support/clip_choice.rs"]
mod clip_choice;
#[path = "support/description_margins.rs"]
mod description_margins;
#[path = "support/indexed.rs"]
mod indexed;
#[path = "support/line_clamp.rs"]
mod line_clamp;
#[path = "support/line_height.rs"]
mod line_height;
#[path = "support/live_font.rs"]
mod live_font;
#[path = "support/saved_word.rs"]
mod saved_word;
#[cfg(exact_native)]
#[path = "support/translate_math.rs"]
mod translate_math;
#[path = "support/width.rs"]
mod width;

const VIEWPORT: Viewport = Viewport {
    width: 390.,
    height: 844.,
    font: 17.,
};

struct Measurer;
impl exact_scene::text::StyledPlatform for Measurer {
    fn measure(&self, request: &exact_scene::text::Measurement<'_>) -> Metrics {
        let text: String = request
            .runs
            .iter()
            .map(|r| AsRef::<str>::as_ref(&r.text))
            .collect();
        let size = request.runs.first().map_or(17., |r| r.style.font_size);
        let width = (text.chars().count() as f32 * size * 0.5).max(1.);
        let width = match request.width {
            exact_scene::text::AxisOffer::Definite(limit) => width.min(limit),
            exact_scene::text::AxisOffer::MinContent | exact_scene::text::AxisOffer::MaxContent => {
                width
            }
        };
        Metrics {
            width,
            height: size * 1.2,
            baseline: size,
        }
    }
}

fn measured() -> HostInputs {
    HostInputs {
        viewport: VIEWPORT,
        platform: Box::new(Measurer),
        column: StyleColumn::Web,
    }
}

fn drain_scene(engine: &mut impl Engine, snapshot: &mut Snapshot) {
    while let Some(rev) = engine.take_revision().unwrap() {
        let h = rev.header;
        snapshot.apply(&rev).unwrap();
        assert_eq!(
            engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
            Verdict::Accepted
        );
    }
}

fn find(engine: &mut impl Engine, id: &str) -> Node {
    let Answered::Node(Some(node)) = engine.sync(Question::Find { test_id: id.into() }).unwrap()
    else {
        panic!("missing {id}");
    };
    node
}

fn check_fractional_bars(mut engine: impl Engine) {
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    drain_scene(&mut engine, &mut scene);
    let bar = find(&mut engine, "bar");
    assert_eq!(scene.item(bar).unwrap().node.width, 300.);
    let go = find(&mut engine, "go");
    assert_eq!(engine.post(Event::Press { node: go }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    drain_scene(&mut engine, &mut scene);
    for id in ["bar", "row-0", "row-1", "row-2", "row-3"] {
        let node = find(&mut engine, id);
        let width = scene.item(node).unwrap().node.width;
        assert!((width - 297.18).abs() <= 1. / 64., "{id}: {width}");
    }
}

fn fractional_bar_plan() -> Plan {
    Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/fractional-percent.plan"
    )))
    .unwrap()
}

#[test]
fn fractional_percent_widths_update_existing_bars_and_mount_new_rows() {
    check_fractional_bars(CoreEngine::new(&fractional_bar_plan(), 7, measured()).unwrap());
}

#[test]
fn fractional_percent_parser_is_absent_for_numeric_and_pixel_rows() {
    const PIXELS: Links = include!(concat!(env!("OUT_DIR"), "/row-length.with.rs"));
    const NUMBER: Links = include!(concat!(env!("OUT_DIR"), "/row-length.without.rs"));
    assert_eq!(
        [NUMBER, PIXELS].map(|links| links.selection() & (BOUND_STYLE | MOUNTED_STYLE)),
        [BOUND_STYLE; 2]
    );
}

#[test]
fn fractional_percent_widths_reach_mounted_rows_in_a_generated_product() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/fractional-percent.with.rs"));
    const STATIC_ROWS: Links = include!(concat!(env!("OUT_DIR"), "/fractional-percent.without.rs"));
    let plan = fractional_bar_plan();
    check_fractional_bars(
        CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, measured(), LINKS)
        .unwrap(),
    );
    assert_ne!(LINKS.selection() & MOUNTED_STYLE, 0);
    assert_eq!(STATIC_ROWS.selection() & MOUNTED_STYLE, 0);
}

#[test]
fn fractional_percent_meter_beside_conditional_width_loop_works_in_generated_product() {
    const L: Links = include!(concat!(
        env!("OUT_DIR"),
        "/fractional-percent-conditional.with.rs"
    ));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/fractional-percent-conditional.plan"
    )))
    .unwrap();
    let mut engine = CoreEngine::<
        { L.data.is_some() },
        { edits(&L) },
        { routes(&L) },
        { L.selection() },
    >::product(&plan, 7, measured(), L)
    .unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    drain_scene(&mut engine, &mut scene);
    for (button, expected) in [("half", 150.), ("thirds", 200.01), ("five", 249.99)] {
        let node = find(&mut engine, button);
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted, "{button}");
        drain_scene(&mut engine, &mut scene);
        let width = scene.item(find(&mut engine, "bar")).unwrap().node.width;
        assert!((width - expected).abs() <= 1. / 64., "{button}: {width}");
    }
}

#[cfg(exact_native)]
#[path = "support/text_selection.rs"]
mod text_selection;

#[test]
fn route_text_colour_tracks_the_selected_tab() {
    const WITH: Links = include!(concat!(env!("OUT_DIR"), "/route-colour.with.rs"));
    const WITHOUT: Links = include!(concat!(env!("OUT_DIR"), "/route-colour.without.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/route-colour.plan"
    )))
    .unwrap();

    fn check(mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        let home = (0x111111ff, 0xeeeeeeff);
        let cart = (0x222222ff, 0xddddddff);
        for (press, expected) in [(None, home), (Some("cart"), cart), (Some("home"), home)] {
            if let Some(id) = press {
                let node = find(&mut engine, id);
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
            }
            drain_scene(&mut engine, &mut scene);
            let node = find(&mut engine, "name");
            let (colour, _) = scene.row::<exact_scene::TextColour>(node).unwrap();
            assert_eq!((colour.light, colour.dark), expected);
        }
    }

    check(CoreEngine::new(&plan, 7, measured()).unwrap());
    check(
        CoreEngine::<
            { WITH.data.is_some() },
            { edits(&WITH) },
            { routes(&WITH) },
            { WITH.selection() },
        >::product(&plan, 7, measured(), WITH)
        .unwrap(),
    );
    assert_eq!(WITH.selection() ^ WITHOUT.selection(), GUARD_CALLS);
    let missing = WITHOUT
        .in_column(StyleColumn::Web)
        .admit_linked::<{ WITHOUT.data.is_some() }, { WITHOUT.selection() }>(&plan)
        .unwrap()
        .missing;
    assert_eq!(
        missing.get("style-binding.computed"),
        Some(&1),
        "{missing:?}"
    );
}

#[test]
fn display_slot_fill_keeps_the_callers_item_without_local_state() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/display-fill.links.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/display-fill.plan"
    )))
    .unwrap();
    assert_eq!(
        plan.component_use_frames
            .iter()
            .filter(|f| f.slot_arm.is_some())
            .count(),
        2
    );
    assert!(plan.slots.iter().all(|s| s.owner.is_none()));
    assert!(plan
        .nodes
        .iter()
        .all(|n| n.arm.is_none() || n.handlers.is_empty()));

    fn check(mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let node = find(&mut engine, "apply");
        assert_eq!(scene.item(node).unwrap().node.y, 32.);
        for y in [8., 32.] {
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            drain_scene(&mut engine, &mut scene);
            assert_eq!(scene.item(node).unwrap().node.y, y);
        }
    }
    check(CoreEngine::new(&plan, 7, measured()).unwrap());
    check(
        CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, measured(), LINKS)
        .unwrap(),
    );
}

#[test]
fn display_nested_rows_keep_component_arguments_and_slot_fills() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/display-nested.links.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/display-nested.plan"
    )))
    .unwrap();
    assert_eq!(plan.component_defs.len(), 2);
    assert_eq!(plan.component_uses.len(), 4);
    assert_eq!(
        plan.component_use_frames
            .iter()
            .filter(|f| f.slot_arm.is_some())
            .count(),
        2
    );

    fn check(mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let query = find(&mut engine, "query");
        let row = find(&mut engine, "row");
        assert_eq!(scene.item(query).unwrap().node.y, 44.);
        for (node, y) in [(query, 32.), (row, 8.), (query, 20.), (row, 44.)] {
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            drain_scene(&mut engine, &mut scene);
            assert_eq!(scene.item(query).unwrap().node.y, y);
        }
    }
    check(CoreEngine::new(&plan, 7, measured()).unwrap());
    check(
        CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, measured(), LINKS)
        .unwrap(),
    );
}

#[test]
fn a_bound_display_needs_the_scope_check_and_a_colour_does_not() {
    const WITH: Links = include!(concat!(env!("OUT_DIR"), "/display-length.with.rs"));
    const COLOUR: Links = include!(concat!(env!("OUT_DIR"), "/colour.links.rs"));
    const NO_SCOPE: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            display_scope: None,
            ..*WITH.styles.unwrap()
        }),
        ..WITH
    };
    assert!(COLOUR.styles.unwrap().display_scope.is_none());
    assert!(WITH.styles.unwrap().display_scope.is_some());
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/display-length.plan"
    )))
    .unwrap();
    let missing = NO_SCOPE
        .in_column(StyleColumn::Web)
        .admit_linked::<{ WITH.data.is_some() }, { WITH.selection() }>(&plan)
        .unwrap()
        .missing;
    assert_eq!(
        missing.get("style-binding.computed"),
        Some(&1),
        "{missing:?}"
    );
}

#[test]
fn display_guards_accept_only_the_keyword_in_the_generated_plan() {
    use exact_kernel_style::{PropId, StyleId};
    use exact_plan::BindingKind;

    const WITH: Links = include!(concat!(env!("OUT_DIR"), "/display-length.with.rs"));
    let mut plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/display-length.plan"
    )))
    .unwrap();
    let computed = |kind, id| {
        plan.bindings
            .iter()
            .enumerate()
            .find(|(_, b)| {
                b.kind == kind && b.id == id && exact_core_plan::literal_value(&plan, b).is_none()
            })
            .unwrap()
    };
    let (panel, _) = computed(BindingKind::Style, StyleId::Display as u16);
    let (_, text) = computed(BindingKind::Prop, PropId::Text as u16);
    // Both expressions use the same guard, but the text returns the colour named flex.
    plan.bindings.to_mut()[panel].expr = text.expr;
    let plan = Plan::decode(&plan.encode()).unwrap();
    let reason = CoreEngine::new(&plan, 7, measured()).err().unwrap();
    assert!(reason.contains("style-binding.computed"), "{reason}");
    let missing = WITH
        .in_column(StyleColumn::Web)
        .admit_linked::<{ WITH.data.is_some() }, { WITH.selection() }>(&plan)
        .unwrap()
        .missing;
    assert_eq!(missing.get("style.value-unlinked"), Some(&1), "{missing:?}");
}

#[test]
fn only_a_bound_block_selects_the_flow_checks() {
    const WITH: Links = include!(concat!(env!("OUT_DIR"), "/bound-block.with.rs"));
    const WITHOUT: Links = include!(concat!(env!("OUT_DIR"), "/bound-block.without.rs"));
    const LITERAL: Links = include!(concat!(env!("OUT_DIR"), "/flex.without.rs"));
    assert!(WITH.styles.unwrap().block.is_some());
    assert!(LITERAL.styles.and_then(|s| s.block).is_none());
    assert!(WITHOUT.styles.unwrap().block.is_none());

    const OPTION: Links = include!(concat!(env!("OUT_DIR"), "/block-option.with.rs"));
    assert_eq!(WITH.selection() & exact_core_plan::OPTIONAL_DISPLAY, 0);
    assert_ne!(OPTION.selection() & exact_core_plan::OPTIONAL_DISPLAY, 0);
    // Keep the option parser and remove only the block guard's option check.
    const MIXED: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            block: WITH.styles.unwrap().block,
            ..*OPTION.styles.unwrap()
        }),
        ..OPTION
    };
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/block-option.plan"
    )))
    .unwrap();
    let missing = MIXED
        .in_column(StyleColumn::Web)
        .admit_linked::<{ MIXED.data.is_some() }, { MIXED.selection() }>(&plan)
        .unwrap()
        .missing;
    assert_eq!(
        missing.get("style-binding.computed"),
        Some(&1),
        "{missing:?}"
    );
}

#[test]
fn route_font_size_tracks_the_selected_tab_and_the_host_body() {
    const WITH: Links = include!(concat!(env!("OUT_DIR"), "/route-font.with.rs"));
    const WITHOUT: Links = include!(concat!(env!("OUT_DIR"), "/route-font.without.rs"));
    let plan = Plan::decode(include_bytes!(concat!(env!("OUT_DIR"), "/route-font.plan"))).unwrap();

    fn check(label: &str, mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        for (tab, font, expected) in [
            (None, None, 14.),
            (Some("cart"), None, 17.),
            (None, Some(24.), 19.),
            (Some("home"), None, 14.),
            (Some("cart"), None, 19.),
            (None, Some(16.), 16.),
        ] {
            if let Some(id) = tab {
                let node = find(&mut engine, id);
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted, "{label} switched to {id}");
            }
            if let Some(font) = font {
                assert_eq!(
                    engine.resize(Viewport { font, ..VIEWPORT }),
                    Verdict::Accepted
                );
            }
            drain_scene(&mut engine, &mut scene);
            let title = find(&mut engine, "title");
            let (row, _) = scene.row::<exact_scene::Font>(title).unwrap();
            assert_eq!(row.size, expected, "{label} after {tab:?}, body {font:?}");
        }
    }

    check("dynamic", CoreEngine::new(&plan, 7, measured()).unwrap());
    check(
        "generated",
        CoreEngine::<
            { WITH.data.is_some() },
            { edits(&WITH) },
            { routes(&WITH) },
            { WITH.selection() },
        >::product(&plan, 7, measured(), WITH)
        .unwrap(),
    );
    assert_eq!(WITH.selection() ^ WITHOUT.selection(), GUARD_CALLS);
    let missing = WITHOUT
        .in_column(StyleColumn::Web)
        .admit_linked::<{ WITHOUT.data.is_some() }, { WITHOUT.selection() }>(&plan)
        .unwrap()
        .missing;
    assert_eq!(
        missing.get("style-binding.computed"),
        Some(&1),
        "{missing:?}"
    );
}

#[test]
fn adaptive_grid_uses_available_width_and_centers_capped_cards() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/adaptive-grid.with.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/adaptive-grid.plan"
    )))
    .unwrap();
    fn check(mut engine: impl EnvViewport) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let mut sample = ViewportSample::from_viewport(VIEWPORT);
        for (left, toggle, x, large, small) in [
            (0., false, 0., 188., 188.),
            (60., false, 5., 320., 158.),
            (60., true, 0., 320., 158.),
            (60., true, 5., 320., 158.),
            (86., false, 0., 304., 145.),
            (0., false, 0., 188., 188.),
        ] {
            if toggle {
                let node = find(&mut engine, "toggle");
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
            } else if sample.safe_area.left != left {
                sample.safe_area.left = left;
                assert_eq!(engine.resize_with_sample(sample), Verdict::Accepted);
            }
            drain_scene(&mut engine, &mut scene);
            for (id, offset, size) in [("large", x, large), ("small", 0., small)] {
                let card = &scene.item(find(&mut engine, id)).unwrap().node;
                assert_eq!(
                    (card.x, card.width, card.height),
                    (offset, size, size),
                    "{id} left={left}"
                );
            }
        }
    }
    check(CoreEngine::new(&plan, 7, measured()).unwrap());
    check(
        CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, measured(), LINKS)
        .unwrap(),
    );
}

#[test]
fn mounted_notice_keeps_its_position_and_size_calculations_after_a_window_change() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/notice-inset.with.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/notice-inset.plan"
    )))
    .unwrap();
    fn check(mut engine: impl EnvViewport) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let mut sample = ViewportSample::from_viewport(VIEWPORT);
        sample.safe_area.top = 47.;
        sample.safe_area.left = 9.;
        for (action, frame) in [
            ("show", [-16., 16., 171., 12., 370., 807.703125]),
            ("insets", [-7., 63., 171., 12., 370., 807.703125]),
            ("switch", [-7., 47., 171., 12., 199., 807.703125]),
            ("resize", [-7., 16., 171., 12., 199., 807.703125]),
            ("shift", [16.375, 12., 194.375, 0., 187.625, 831.078125]),
            ("switch", [16.375, 4.625, 194.375, 0., 397.375, 831.078125]),
        ] {
            if matches!(action, "insets" | "resize") {
                if action == "resize" {
                    sample.safe_area.top = 12.;
                }
                assert_eq!(engine.resize_with_sample(sample), Verdict::Accepted);
            } else {
                let node = find(&mut engine, action);
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted, "{action}");
            }
            drain_scene(&mut engine, &mut scene);
            let [n, e] = ["notice", "end"].map(|t| scene.item(find(&mut engine, t)).unwrap().node);
            assert_eq!([n.x, n.y, n.width, n.height, e.x, e.y], frame, "{action}");
        }
    }
    check(CoreEngine::new(&plan, 7, measured()).unwrap());
    check(
        CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, measured(), LINKS)
        .unwrap(),
    );
}

#[test]
fn pull_offset_keeps_live_host_inputs_in_a_mounted_product() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/photo-pull.with.rs"));
    let plan = Plan::decode(include_bytes!(concat!(env!("OUT_DIR"), "/photo-pull.plan"))).unwrap();
    fn check(mut engine: impl EnvViewport) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let mut sample = ViewportSample::from_viewport(VIEWPORT);
        sample.safe_area.top = 62.;
        sample.safe_area.left = 9.;
        for (action, w, h) in [
            ("show", 177.5, 422.),
            ("insets", 168.5, 391.),
            ("pull", 151.125, 408.375),
            ("resize", 151.125, 428.375),
            ("extend", 0., 601.),
        ] {
            if matches!(action, "insets" | "resize") {
                if action == "resize" {
                    sample.safe_area.top = 22.;
                }
                assert_eq!(engine.resize_with_sample(sample), Verdict::Accepted);
            } else {
                let node = find(&mut engine, action);
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
            }
            drain_scene(&mut engine, &mut scene);
            let photo = scene.item(find(&mut engine, "photo")).unwrap().node;
            assert_eq!((photo.width, photo.height), (w, h), "{action}");
        }
    }
    check(CoreEngine::new(&plan, 7, measured()).unwrap());
    check(
        CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, measured(), LINKS)
        .unwrap(),
    );
}

#[test]
fn a_calculated_line_height_inherits_and_tracks_the_root_and_viewport() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/responsive-leading.with.rs"));
    const WITHOUT: Links = include!(concat!(env!("OUT_DIR"), "/responsive-leading.without.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/responsive-leading.plan"
    )))
    .unwrap();
    assert!(WITHOUT.styles.unwrap().font_math.is_none());
    assert!(LINKS.styles.unwrap().font_math.is_some());
    const MISSING: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            font_math: None,
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    let report = MISSING
        .in_column(StyleColumn::Web)
        .admit_linked::<{ LINKS.data.is_some() }, { LINKS.selection() }>(&plan)
        .unwrap();
    assert_eq!(
        report.missing.get("style.value-unlinked"),
        Some(&1),
        "{:?}",
        report.missing
    );

    assert_eq!(
        report.missing.get("style.font-calculation-unlinked"),
        Some(&1),
        "{:?}",
        report.missing
    );

    use line_height::host;
    fn check(mut engine: impl EnvViewport) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        for (width, font, height) in [
            (390., 17., 14.875),
            (500., 17., 14.875),
            (500., 28., 16.),
            (300., 28., 12.),
            (390., 16., 14.),
        ] {
            let v = Viewport {
                width,
                font,
                ..VIEWPORT
            };
            assert!(matches!(
                engine.resize_with_sample(ViewportSample::from_viewport(v)),
                Verdict::Accepted | Verdict::Idle
            ));
            drain_scene(&mut engine, &mut scene);
            for (id, expected) in [("axis", height), ("fixed", 13.), ("bound", height)] {
                let node = find(&mut engine, id);
                assert_eq!(scene.row::<exact_scene::Font>(node).unwrap().0.size, 11.);
                assert_eq!(
                    scene.item(node).unwrap().node.height,
                    expected,
                    "{id} at {v:?}"
                );
            }
        }
        for expected in [12., 14.] {
            let node = find(&mut engine, "flip");
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            drain_scene(&mut engine, &mut scene);
            let bound = find(&mut engine, "bound");
            assert_eq!(scene.item(bound).unwrap().node.height, expected);
        }
    }
    check(CoreEngine::new(&plan, 7, host()).unwrap());
    check(
        CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, host(), LINKS)
        .unwrap(),
    );
}

#[test]
fn responsive_font_inherits_and_follows_viewport_and_reader_settings() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/responsive-font.with.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/responsive-font.plan"
    )))
    .unwrap();
    fn check(mut engine: impl EnvViewport) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        let check_sizes = |engine: &mut _, scene: &mut Snapshot, expected: f32| {
            drain_scene(engine, scene);
            for (id, size) in [("label", expected), ("entry", expected / 2. + 1.)] {
                let node = find(engine, id);
                assert_eq!(scene.row::<exact_scene::Font>(node).unwrap().0.size, size);
                assert!((scene.item(node).unwrap().node.height - size * 1.2).abs() <= 1. / 64.);
            }
        };
        check_sizes(&mut engine, &mut scene, 12.);
        for (width, font, expected) in [(500., 16., 15.), (1000., 16., 16.), (1000., 32., 22.)] {
            let viewport = Viewport {
                width,
                font,
                ..VIEWPORT
            };
            assert_eq!(engine.resize(viewport), Verdict::Accepted);
            check_sizes(&mut engine, &mut scene, expected);
            assert_eq!(
                engine.resize_with_sample(ViewportSample::from_viewport(viewport)),
                Verdict::Idle
            );
        }
        let oversize = ViewportSample::from_viewport(Viewport {
            width: 320.,
            height: 20_000_000.,
            ..VIEWPORT
        });
        assert_eq!(engine.resize_with_sample(oversize), Verdict::CommitRefused);
        assert!(engine.take_revision().unwrap().is_none());
        assert_eq!(
            engine.resize_with_sample(ViewportSample::from_viewport(VIEWPORT)),
            Verdict::Accepted
        );
        check_sizes(&mut engine, &mut scene, 12.);
    }
    let admitted =
        exact_core_plan::Admitted::<{ LINKS.data.is_some() }, { LINKS.selection() }>::new(
            plan.clone(),
            LINKS.in_column(StyleColumn::Terminal),
        )
        .unwrap();
    let env = exact_core::layout_seam::LayoutEnv {
        viewport: [500., 700.],
        safe_area: [12., 3., 4., 5.],
        ..Default::default()
    };
    let inputs = |id| exact_core::layout_seam::SessionInputs {
        layout_env: Some(env),
        ..exact_core::layout_seam::SessionInputs::from(id)
    };
    let space = exact_core::layout_seam::Constraints::from_points(320., 700.).unwrap();
    let first = admitted.boot(inputs(1), space, "/", 0.).unwrap();
    let carry = first.extract_terminal_carry(&first.snapshot_root_slot_inits(), Default::default());
    let (restored, _, _) = admitted
        .boot_terminal_with_carry(inputs(2), space, "/", 0., Default::default(), None, &carry)
        .unwrap();
    for session in [&first, &restored] {
        assert_eq!(session.core().layout_env(), Some(&env));
        for (name, units) in [("label", 15 * 64), ("entry", 8 * 64 + 32)] {
            let node = session.target(name).unwrap();
            assert_eq!(
                session.core().computed_style(node).unwrap().font_size,
                units
            );
        }
    }
    const MISSING: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            font_math: None,
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    let report = MISSING
        .in_column(StyleColumn::Web)
        .admit_linked::<{ LINKS.data.is_some() }, { LINKS.selection() }>(&plan)
        .unwrap();
    assert!(!report.missing.is_empty());
    check(CoreEngine::new(&plan, 7, measured()).unwrap());
    check(
        CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, measured(), LINKS)
        .unwrap(),
    );
}

#[test]
fn only_bound_horizontal_overflow_selects_the_port_check() {
    const WITH: Links = include!(concat!(env!("OUT_DIR"), "/bound-overflow.with.rs"));
    const WITHOUT: Links = include!(concat!(env!("OUT_DIR"), "/bound-overflow.without.rs"));
    assert!(WITH.clips.unwrap().horizontal_ports.is_some());
    assert!(WITHOUT.clips.unwrap().horizontal_ports.is_none());
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/bound-overflow.plan"
    )))
    .unwrap();
    let mut engine = CoreEngine::<
        { WITH.data.is_some() },
        { edits(&WITH) },
        { routes(&WITH) },
        { WITH.selection() },
    >::product(&plan, 7, measured(), WITH)
    .unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    drain_scene(&mut engine, &mut scene);
    for (toggle, maximum) in [(false, 160.), (true, 140.), (true, 160.)] {
        if toggle {
            let node = find(&mut engine, "apply");
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            drain_scene(&mut engine, &mut scene);
        }
        let scroll = Event::Scroll {
            node: find(&mut engine, "port"),
            motion: ScrollMotion::End,
            position: None,
        };
        assert_eq!(engine.post(scroll), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        let Cause::Event(Event::Scroll {
            position: Some(pos),
            ..
        }) = engine.turns(0).last().unwrap().cause
        else {
            panic!("missing scroll position");
        };
        assert_eq!((pos.offset, pos.maximum), (maximum, maximum));
    }
    let stripped = Links {
        clips: WITHOUT.clips,
        ..WITH
    };
    let missing = stripped
        .in_column(StyleColumn::Web)
        .admit_linked::<{ WITH.data.is_some() }, { WITH.selection() }>(&plan)
        .unwrap()
        .missing;
    assert_eq!(
        missing.get("style-binding.computed"),
        Some(&1),
        "{missing:?}"
    );
}

#[test]
fn grid_choices_only_need_the_mounted_table_in_the_keyed_forest() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/grid-choice-only.with.rs"));
    const LITERAL: Links = include!(concat!(env!("OUT_DIR"), "/grid-lines.with.rs"));
    const COLOUR: Links = include!(concat!(env!("OUT_DIR"), "/binding.with.rs"));
    let guard = |links: Links| links.styles.and_then(|unit| unit.grid?.guard_in_scope);
    assert!(guard(LITERAL).is_none());
    assert!(guard(COLOUR).is_none());
    assert!(guard(LINKS).is_some());
    const REGION: Links = include!(concat!(env!("OUT_DIR"), "/grid-region.with.rs"));
    const BETWEEN: Links = include!(concat!(env!("OUT_DIR"), "/grid-between.with.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/grid-region.plan"
    )))
    .unwrap();
    let arm = plan.regions[0].arms.iter().next().unwrap();
    let in_scope = guard(REGION).unwrap();
    assert!(in_scope(&plan, Some(arm), arm));
    assert!(!in_scope(&plan, None, arm));
    assert_ne!(BETWEEN.selection() & MOUNTED_STYLE, 0);
    assert_ne!(REGION.selection() & MOUNTED_STYLE, 0);
    assert_eq!(
        LINKS.selection() & (BOUND_STYLE | MOUNTED_STYLE),
        BOUND_STYLE
    );
}

#[path = "support/outline.rs"]
mod outline;
#[path = "support/visibility.rs"]
mod visibility;

/// The links that a build generates admit the app that they were generated for.
#[test]
fn an_android_product_admits_a_property_that_only_android_reads() {
    for (name, plan) in android_cases::products() {
        macro_rules! missing {
            ($($case:literal),*) => {
                match name {
                    $($case => {
                        const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/", $case, ".links.rs"));
                        LINKS.admit_linked_on::<{ LINKS.data.is_some() }, { LINKS.selection() }>(
                            exact_core_plan::AdmissionHost::AndroidCanvas, &plan, |_, _| {},
                        ).unwrap().missing
                    })*
                    _ => panic!("no product for {name}"),
                }
            }
        }
        let missing = missing!(
            "vertical",
            "vertical-branch",
            "underline-offset",
            "versions",
            "window-requests"
        );
        assert!(missing.is_empty(), "{name}: {missing:?}");
    }
}

#[test]
fn an_android_product_shows_the_first_version_that_fits_and_hides_the_others() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/versions.links.rs"));
    let plan = android_cases::products()
        .into_iter()
        .find_map(|(name, plan)| (name == "versions").then_some(plan))
        .unwrap();
    fn check(mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        for (shown, hidden) in [("full", "short"), ("short", "full"), ("full", "short")] {
            drain_scene(&mut engine, &mut scene);
            let [shown, hidden] = [shown, hidden].map(|id| find(&mut engine, id));
            assert!(!scene.display_none(shown) && scene.display_none(hidden));
            assert_ne!(scene.item(shown).unwrap().node.height, 0.);
            assert_eq!(scene.item(hidden).unwrap().node.height, 0.);
            let node = find(&mut engine, "change");
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
        }
    }
    check(CoreEngine::new(&plan, 7, measured()).unwrap());
    check(
        CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, measured(), LINKS)
        .unwrap(),
    );
}

#[test]
fn an_android_product_moves_an_underline_by_an_open_or_calculated_distance() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/underline-offset.links.rs"));
    let plan = android_cases::products()
        .into_iter()
        .find_map(|(name, plan)| (name == "underline-offset").then_some(plan))
        .unwrap();
    fn check(mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        let mut expect = |engine: &mut _, line, width| {
            drain_scene(engine, &mut scene);
            for (id, wanted) in [("line", line), ("width", width)] {
                let node = find(engine, id);
                let (row, _) = scene.row::<exact_scene::TextLineInk>(node).unwrap();
                assert_eq!((row.lines & 4, row.underline_offset), (4, wanted), "{id}");
            }
        };
        expect(&mut engine, 10., VIEWPORT.width / 100.);
        // The links hold each written value, and no `0`.
        for line in [0., VIEWPORT.width / 25.] {
            let node = find(&mut engine, "change");
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            expect(&mut engine, line, -4.);
        }
        let narrow = Viewport {
            width: 150.,
            ..VIEWPORT
        };
        assert_eq!(engine.resize(narrow), Verdict::Accepted);
        expect(&mut engine, 6., -4.);
    }
    check(CoreEngine::new(&plan, 7, measured()).unwrap());
    check(
        CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, measured(), LINKS)
        .unwrap(),
    );
}

#[test]
fn each_selected_entry_agrees_and_its_absence_refuses_at_admission() {
    let mut failures = vec![];
    let mut bits = 0u32;
    macro_rules! pair {
        ($name:literal, $bit:expr, $($key:literal),+ $(; $positions:expr)? $(=> $inspect:path)?) => {{
            #[inline(never)]
            fn compare(bits: &mut u32, failures: &mut Vec<String>) {
                const WITH: Links = include!(concat!(env!("OUT_DIR"), "/", $name, ".with.rs"));
                const WITHOUT: Links =
                    include!(concat!(env!("OUT_DIR"), "/", $name, ".without.rs"));
                let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".plan"));
                let p = Plan::decode(bytes).unwrap();
                let bit = $bit;
                assert_eq!(WITH.selection() ^ WITHOUT.selection(), bit, "{}", $name);
                assert_eq!(WITH.selection() & bit, bit);
                assert_eq!(*bits & bit, 0);
                *bits |= bit;
                let missing = WITHOUT
                    .in_column(StyleColumn::Web)
                    .admit_linked::<{ WITHOUT.data.is_some() }, { WITHOUT.selection() }>(&p)
                    .unwrap()
                    .missing;
                let refusal = CoreEngine::<
                    { WITHOUT.data.is_some() },
                    { edits(&WITHOUT) },
                    { routes(&WITHOUT) },
                    { WITHOUT.selection() },
                >::product(&p, 7, measured(), WITHOUT)
                .err();
                if bit == LISTS {
                    let advice = "Regenerate the product links with the list entry";
                    assert!(refusal.as_deref().unwrap().contains(advice));
                }
                let mut selected = CoreEngine::<
                    { WITH.data.is_some() },
                    { edits(&WITH) },
                    { routes(&WITH) },
                    { WITH.selection() },
                >::product(&p, 7, measured(), WITH)
                .unwrap();
                let mut full = CoreEngine::new(&p, 7, measured()).unwrap();
                selected.open("/").unwrap();
                full.open("/").unwrap();
                let (mut s_snap, mut f_snap) = (Snapshot::default(), Snapshot::default());
                let toggle = p.bindings.iter().any(|b| {
                    b.kind == exact_plan::BindingKind::Prop
                        && b.id == exact_kernel_style::PropId::TestId as u16
                        && exact_core_plan::literal_value(&p, &b)
                            .is_some_and(|v| v.as_str() == Some("apply"))
                });
                let mut ok = true;
                let presses = if toggle { 2 } else { 0 };
                for turn in 0..=presses {
                    if turn != 0 {
                        let node = find(&mut selected, "apply");
                        assert_eq!(selected.post(Event::Press { node }), Verdict::Queued);
                        assert_eq!(selected.run(), Verdict::Accepted, "{} press {turn}", $name);
                        let node = find(&mut full, "apply");
                        assert_eq!(full.post(Event::Press { node }), Verdict::Queued);
                        assert_eq!(full.run(), Verdict::Accepted);
                    }
                    drain_scene(&mut selected, &mut s_snap);
                    drain_scene(&mut full, &mut f_snap);
                    ok &= s_snap.tables() == f_snap.tables();
                    $(
                        let button = find(&mut selected, "apply");
                        assert_eq!(s_snap.item(button).unwrap().node.y, ($positions)[turn], "{}", $name);
                    )?
                    $(
                        $inspect(&mut selected, &s_snap, turn);
                        $inspect(&mut full, &f_snap, turn);
                    )?
                }
                let keys = [$($key),+];
                if missing.len() != keys.len()
                    || keys.iter().any(|&key| !missing.contains_key(key)
                        || !refusal.as_deref().is_some_and(|s| s.contains(key)))
                    || !ok
                {
                    failures.push(format!(
                        "{} needs {keys:?}: {missing:?}, refusal={refusal:?}, tables_equal={ok}",
                        $name
                    ));
                }
            }
            compare(&mut bits, &mut failures);
        }};
    }
    pair!(
        "outline",
        outline::ROW,
        "style.outline_style",
        "regions.arm-bindings"
    );
    pair!("columns", CARRIED, "prop.disabled");
    pair!("schedule", SCHEDULED, "send.schedule-unlinked");
    pair!("state", STATEFUL, "evaluator.unlinked", "layout.text-root");
    pair!("styles", STYLED, "style.unlinked", "layout.text-root");
    pair!("binding", BOUND_STYLE, "style-binding.computed");
    pair!("root-font", ROOT_FONT, "command.setRootFontSize");
    pair!("paint", MOUNTED_STYLE, "paint.unlinked");
    pair!("borders", BORDERS, "style.border-unlinked");
    pair!("words", PROPERTY_WORDS, "property-words.unlinked");
    pair!("lists", LISTS, "node.List");
    pair!("routes", 0, "routes.unlinked");
    pair!("editor", MUTATION_OWNERS, "mutations.owner-unlinked");
    pair!(
        "viewport-minima",
        exact_core_plan::VIEWPORT_MINIMA,
        "layout.positioned-viewport-geometry"
    );
    pair!("hidden-text", HIDDEN_TEXT, "style.visibility");
    pair!("display-length", GUARD_CALLS, "style-binding.computed");
    assert_eq!(
        bits,
        u32::from(u8::MAX)
            | outline::ROW
            | HIDDEN_TEXT
            | ROOT_FONT
            | LISTS
            | MUTATION_OWNERS
            | exact_core_plan::VIEWPORT_MINIMA
            | GUARD_CALLS
    );
    // The same bit selects the regional reader in a product with keyed rows.
    bits = 0;
    pair!(
        "hidden-scroll-text",
        HIDDEN_TEXT,
        "style.visibility",
        "regions.arm-bindings"; [48., 0., 48.]
    );
    assert_eq!(bits, HIDDEN_TEXT);
    bits = 0;
    pair!(
        "hidden-slot-text", HIDDEN_TEXT, "style.visibility", "regions.arm-bindings";
        [48., 0., 48.] => visibility::check_fill
    );
    pair!("silent-cue", GUARD_CALLS, "value.style.press_haptic");
    pair!("bound-block", 0, "style.value-unlinked"; [28., 0., 28.]);
    pair!("block-slot", 0, "style.value-unlinked"; [0., 24., 0.]);
    pair!("block-option", 0, "style.value-unlinked"; [24., 0., 24.]);
    pair!("block-region", 0, "style.value-unlinked"; [24., 0., 24.]);
    pair!(
        "descriptions",
        0,
        "value.prop.semanticTag.dl",
        "value.prop.semanticTag.dd"
    );
    pair!("bound-overflow", 0, "style.value-unlinked");
    pair!("offset-basis", 0, "layout.positioned-percent-block-offset");
    pair!("button-frame", 0, "layout.button-frame-unlinked");
    pair!("flex", 0, "layout.solver.flex");
    pair!("grid", 0, "layout.solver.grid");
    pair!("grid-choice-only", 0, "style.value-unlinked");
    pair!("grid-region", 0, "evaluator.body-unlinked");
    pair!("grid-between", 0, "evaluator.body-unlinked");
    pair!("grid-columns", 0, "style.value-unlinked");
    pair!("grid-lines", 0, "style.value-unlinked");
    pair!("style-value", 0, "style.value-unlinked");
    pair!("body", 0, "evaluator.body-unlinked");
    pair!("display-includes", 0, "evaluator.body-unlinked");
    pair!("display-index-of", 0, "evaluator.body-unlinked");
    pair!("display-prefix-suffix", 0, "evaluator.body-unlinked");
    pair!("clips", 0, "layout.clips-unlinked");
    pair!("theme", 0, "theme.unlinked");
    pair!("regions", 0, "regions.unlinked");
    pair!("kept", 0, "regions.kept-unlinked");
    pair!("data", 0, "resources.unlinked");
    pair!("fetch", 0, "fetches.unlinked");
    pair!("send", 0, "send.unlinked");
    pair!("call-send", 0, "send.call-unlinked");
    pair!("baked", 0, "style-literal.unlinked");
    pair!("bound-paint", 0, "paint.binding-unlinked");
    pair!("bound-box", 0, "style.binding-unlinked");
    pair!("display-empty", 0, "evaluator.body-unlinked");
    pair!("display-first", 0, "evaluator.body-unlinked");
    pair!("display-at", 0, "evaluator.body-unlinked"; [24., 36., 24.]);
    pair!("bound-value", 0, "style.value-unlinked");
    pair!("metric", 0, "style.metric-unlinked");
    pair!("edge-binding", 0, "style.border-binding-unlinked");
    pair!("fixed-paint", 0, "paint.unlinked");
    pair!("named", 0, "style.named-unlinked");
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn prefix_row_background_moves_between_retained_rows() {
    const WITH: Links = include!(concat!(env!("OUT_DIR"), "/prefix-rows.with.rs"));
    const WITHOUT: Links = include!(concat!(env!("OUT_DIR"), "/prefix-rows.without.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/prefix-rows.plan"
    )))
    .unwrap();

    fn check(mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let root = scene.tables().roots[0];
        let &[button, first, second] = scene.item(root).unwrap().children.as_slice() else {
            panic!("expected the button and both search results");
        };
        let rows = [first, second];
        let generations = rows.map(|id| scene.item(id).unwrap().node.generation);
        let normal = (0xffffffff, 0x222222ff);
        let hit = (0xffcc88ff, 0x443311ff);
        for (turn, expected) in [[normal, normal], [hit, normal], [normal, hit]]
            .into_iter()
            .enumerate()
        {
            if turn != 0 {
                assert_eq!(engine.post(Event::Press { node: button }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
                drain_scene(&mut engine, &mut scene);
            }
            assert_eq!(scene.item(root).unwrap().children, [button, first, second]);
            assert_eq!(
                rows.map(|id| scene.item(id).unwrap().node.generation),
                generations
            );
            for (node, pair) in rows.into_iter().zip(expected) {
                let (paint, _) = scene.row::<exact_scene::Paint>(node).unwrap();
                assert_eq!((paint.background_light, paint.background_dark), pair);
            }
        }
    }

    check(CoreEngine::new(&plan, 7, measured()).unwrap());
    check(
        CoreEngine::<
            { WITH.data.is_some() },
            { edits(&WITH) },
            { routes(&WITH) },
            { WITH.selection() },
        >::product(&plan, 7, measured(), WITH)
        .unwrap(),
    );
    assert_eq!(WITH.selection() ^ WITHOUT.selection(), GUARD_CALLS);
    let missing = WITHOUT
        .in_column(StyleColumn::Web)
        .admit_linked::<{ WITHOUT.data.is_some() }, { WITHOUT.selection() }>(&plan)
        .unwrap()
        .missing;
    for key in ["style-binding.computed", "regions.style-binding.computed"] {
        assert_eq!(missing.get(key), Some(&1), "{missing:?}");
    }
    let foreign = Links {
        body: WITHOUT.body,
        ..WITH
    }
    .in_column(StyleColumn::Web)
    .admit_linked::<{ WITH.data.is_some() }, { WITH.selection() }>(&plan)
    .unwrap()
    .missing;
    assert_eq!(
        foreign.get("evaluator.body-unlinked"),
        Some(&1),
        "{foreign:?}"
    );
}

#[test]
fn display_slot_toggle_selects_the_conditional_store_proof() {
    const WITH: Links = include!(concat!(env!("OUT_DIR"), "/display-toggle.with.rs"));
    const WITHOUT: Links = include!(concat!(env!("OUT_DIR"), "/display-toggle.without.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/display-toggle.plan"
    )))
    .unwrap();
    assert_eq!(
        WITH.selection() ^ WITHOUT.selection(),
        exact_core_plan::DISPLAY_TOGGLE
    );
    let missing = WITH
        .in_column(StyleColumn::Web)
        .admit_linked::<{ WITH.data.is_some() }, { WITHOUT.selection() }>(&plan)
        .unwrap()
        .missing;
    assert_eq!(
        missing.get("style-binding.computed"),
        Some(&1),
        "{missing:?}"
    );
    let mut product = CoreEngine::<
        { WITH.data.is_some() },
        { edits(&WITH) },
        { routes(&WITH) },
        { WITH.selection() },
    >::product(&plan, 7, measured(), WITH)
    .unwrap();
    product.open("/").unwrap();
    let mut scene = Snapshot::default();
    drain_scene(&mut product, &mut scene);
    let button = scene.item(scene.tables().roots[0]).unwrap().children[1];
    assert_eq!(scene.item(button).unwrap().node.y, 24.);
    for y in [0., 24.] {
        assert_eq!(product.post(Event::Press { node: button }), Verdict::Queued);
        assert_eq!(product.run(), Verdict::Accepted);
        drain_scene(&mut product, &mut scene);
        assert_eq!(scene.item(button).unwrap().node.y, y);
    }
}

#[test]
fn optional_display_selects_only_the_option_match() {
    const WITH: Links = include!(concat!(env!("OUT_DIR"), "/optional-display.with.rs"));
    const WITHOUT: Links = include!(concat!(env!("OUT_DIR"), "/optional-display.without.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/optional-display.plan"
    )))
    .unwrap();
    assert_eq!(
        WITH.selection() ^ WITHOUT.selection(),
        exact_core_plan::OPTIONAL_DISPLAY
    );
    let missing = WITH
        .in_column(StyleColumn::Web)
        .admit_linked::<{ WITH.data.is_some() }, { WITHOUT.selection() }>(&plan)
        .unwrap()
        .missing;
    assert_eq!(
        missing.get("style-binding.computed"),
        Some(&1),
        "{missing:?}"
    );
    let foreign = Links {
        body: WITHOUT.body,
        ..WITH
    };
    let missing = foreign
        .in_column(StyleColumn::Web)
        .admit_linked::<{ WITH.data.is_some() }, { WITH.selection() }>(&plan)
        .unwrap()
        .missing;
    assert_eq!(
        missing.get("evaluator.body-unlinked"),
        Some(&1),
        "{missing:?}"
    );

    let mut product = CoreEngine::<
        { WITH.data.is_some() },
        { edits(&WITH) },
        { routes(&WITH) },
        { WITH.selection() },
    >::product(&plan, 7, measured(), WITH)
    .unwrap();
    let mut full = CoreEngine::new(&plan, 7, measured()).unwrap();
    product.open("/").unwrap();
    full.open("/").unwrap();
    let (mut actual, mut expected) = (Snapshot::default(), Snapshot::default());
    for (press, y) in [(None, 0.), (Some(1), 24.), (Some(2), 0.)] {
        if let Some(index) = press {
            let node = actual.item(actual.tables().roots[0]).unwrap().children[index];
            assert_eq!(product.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(full.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(product.run(), Verdict::Accepted);
            assert_eq!(full.run(), Verdict::Accepted);
        }
        drain_scene(&mut product, &mut actual);
        drain_scene(&mut full, &mut expected);
        assert_eq!(actual.tables(), expected.tables());
        let button = actual.item(actual.tables().roots[0]).unwrap().children[1];
        assert_eq!(actual.item(button).unwrap().node.y, y);
    }
}

#[path = "support/apple_forms.rs"]
mod apple_forms;

#[test]
fn block_control_needs_its_linked_guard() {
    const WITH: Links = include!(concat!(env!("OUT_DIR"), "/block-control.with.rs"));
    const WITHOUT: Links = include!(concat!(env!("OUT_DIR"), "/block-control.without.rs"));
    assert!(WITHOUT.styles.and_then(|s| s.display_scope).is_none());
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/block-control.plan"
    )))
    .unwrap();
    let missing = WITH
        .in_column(StyleColumn::Web)
        .admit_linked::<{ WITH.data.is_some() }, { WITH.selection() }>(&plan)
        .unwrap()
        .missing;
    assert!(missing.is_empty(), "{missing:?}");
}
