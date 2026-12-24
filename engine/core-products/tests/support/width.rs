use super::*;

#[test]
fn list_length_selects_a_calculated_width_on_mount_and_update() {
    const WITH: Links = include!(concat!(env!("OUT_DIR"), "/card-width.with.rs"));
    const WITHOUT: Links = include!(concat!(env!("OUT_DIR"), "/card-width.without.rs"));
    let plan = Plan::decode(include_bytes!(concat!(env!("OUT_DIR"), "/card-width.plan"))).unwrap();

    fn check(mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let cards = find(&mut engine, "cards");
        assert!(scene.item(cards).unwrap().children.is_empty());
        for (action, count, width) in [("show", 2, 294.), ("shrink", 1, 342.)] {
            let node = find(&mut engine, action);
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted, "{action}");
            drain_scene(&mut engine, &mut scene);
            let rows = &scene.item(cards).unwrap().children;
            assert_eq!(rows.len(), count);
            for &row in rows {
                assert_eq!(scene.item(row).unwrap().node.width, width);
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
}

#[test]
fn computed_box_math_mounts_a_fixed_template_without_other_styles() {
    const L: Links = include!(concat!(env!("OUT_DIR"), "/row-math.links.rs"));
    let plan = Plan::decode(include_bytes!(concat!(env!("OUT_DIR"), "/row-math.plan"))).unwrap();
    let mut product = CoreEngine::<
        { L.data.is_some() },
        { edits(&L) },
        { routes(&L) },
        { L.selection() },
    >::product(&plan, 7, measured(), L)
    .unwrap();
    product.open("/").unwrap();
    let mut scene = Snapshot::default();
    drain_scene(&mut product, &mut scene);
    let row = find(&mut product, "row");
    assert_eq!(scene.item(row).unwrap().node.width, 226.);
}

#[test]
fn computed_box_math_matches_dynamic_layout_on_mount_and_update() {
    const L: Links = include!(concat!(env!("OUT_DIR"), "/box-math.links.rs"));
    let plan = Plan::decode(include_bytes!(concat!(env!("OUT_DIR"), "/box-math.plan"))).unwrap();
    assert_eq!(plan.component_uses.len(), 2);
    let mut dynamic = CoreEngine::new(&plan, 7, measured()).unwrap();
    let mut product = CoreEngine::<
        { L.data.is_some() },
        { edits(&L) },
        { routes(&L) },
        { L.selection() },
    >::product(&plan, 7, measured(), L)
    .unwrap();

    let mut scenes = [Snapshot::default(), Snapshot::default()];
    for step in 0..2 {
        fn advance(engine: &mut impl Engine, scene: &mut Snapshot, step: usize) {
            fn press(engine: &mut impl Engine, id: &str) {
                let node = find(engine, id);
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
            }
            if step == 0 {
                engine.open("/").unwrap();
            } else {
                press(engine, "update");
            }
            drain_scene(engine, scene);
            press(engine, "save");
            drain_scene(engine, scene);
        }
        advance(&mut dynamic, &mut scenes[0], step);
        advance(&mut product, &mut scenes[1], step);
        for (id, widths) in [
            ("third", [97.453125, 0.]),
            ("eighth", [48., 35.]),
            ("cap", [9.1875, 106.65625]),
            ("root", [7.796875, 0.]),
            ("first", [169.1875, 301.6875]),
            ("after", [142.796875, 10.296875]),
            ("derive", [70.796875, 0.]),
            ("call", [5., 5.]),
            ("zero", [9.1875, 141.6875]),
            ("compare", [0., 0.]),
            ("bounds", [9.1875, 106.65625]),
            ("precision", [1., 0.]),
            ("choice", [184., 17.]),
            ("saved", [95., 113.]),
            ("local", [100., 143.]),
            ("option", [158., 145.]),
            ("scale", [304., 15.]),
            ("guard", [161.1875, 151.390625]),
            ("local-guard", [166.59375, 156.796875]),
            ("matched", [174., 161.]),
            ("second", [183.59375, 170.59375]),
            ("nested", [180.390625, 167.390625]),
            ("selected", [186.796875, 10.]),
            ("field", [158., 145.]),
            ("pane", [198., 185.]),
            ("child", [238., 225.]),
            ("filtered", [158., 145.]),
            ("received", [158., 145.]),
            ("indefinite", [40., 40.]),
            ("title", [40., 40.]),
            ("bound", [158., 145.]),
            ("release", [298., 285.]),
            ("release-cap", [29.1875, 132.]),
        ] {
            let frame = |scene: &Snapshot, key| {
                let n = scene.item(key).unwrap().node;
                [n.x, n.y, n.width, n.height]
            };
            let want = frame(&scenes[0], find(&mut dynamic, id));
            let got = frame(&scenes[1], find(&mut product, id));
            assert_eq!(got, want, "{id} at step {step}");
            assert_eq!(got[2], widths[step], "{id} at step {step}");
            match id {
                "call" => assert_eq!(got[..2], [[150.796875, 1.], [18.296875, -131.5]][step]),
                "zero" => assert_eq!(got[3], [16., 19.][step]),
                "indefinite" | "title" => assert_eq!(got[3], 32.),
                "bounds" => assert_eq!(got[3], [8., 15.][step]),
                "compare" => assert_eq!(got[3], [9.1875, 141.6875][step]),
                _ => {}
            }
        }
    }
}

#[test]
fn computed_scroll_padding_credits_only_the_safe_area() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/scroll-padding.with.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/scroll-padding.plan"
    )))
    .unwrap();
    let mut engine = CoreEngine::<
        { LINKS.data.is_some() },
        { edits(&LINKS) },
        { routes(&LINKS) },
        { LINKS.selection() },
    >::product(&plan, 7, measured(), LINKS)
    .unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    drain_scene(&mut engine, &mut scene);
    let port = find(&mut engine, "port");
    let mut sample = ViewportSample::from_viewport(VIEWPORT);
    sample.safe_area.top = 34.;
    assert_eq!(engine.resize_with_sample(sample), Verdict::Accepted);
    drain_scene(&mut engine, &mut scene);
    let value = engine
        .navigation_clearance(scene.header.revision, port)
        .unwrap();
    assert_eq!(
        (value.padding.top, value.credit.top, value.edges),
        (41., 34., 1)
    );
}
