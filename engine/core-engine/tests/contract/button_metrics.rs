use super::*;
use exact_core::layout_seam::ButtonMetrics;

#[test]
fn alternate_title_reserves_width_while_only_the_current_button_is_active() {
    let plan = contract::compile(
        r#"component App:
  state revealed = false
  state french = false
  state large = false
  derive show = french ? "Afficher le caractère" : "Reveal character"
  derive hide = french ? "Masquer" : "Hide"
  derive size = large ? "large" : "regular"
  action toggle:
    revealed = !revealed
  action translate:
    french = true
  action enlarge:
    large = true
  view:
    row gap=6 align-items="center":
      button "Previous" press=translate
      column align-items="stretch":
        button (revealed ? show : hide) buttonStyle="bordered" -exact-control-size=size
          height=0 opacity=0 inert=true aria-hidden=true
        button (revealed ? hide : show) buttonStyle="bordered" -exact-control-size=size press=toggle
      button "Next" press=enlarge
"#,
    )
    .unwrap();
    let eligible = exact_core_plan::button_metrics_eligible_nodes(&plan);
    assert_eq!(eligible.into_iter().filter(|&ok| ok).count(), 2);
    let mut inputs = host(sample(480.));
    inputs.column = exact_core_plan::StyleColumn::Ios;
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, inputs).unwrap();
    engine.set_native_button_sizing(true);
    let capture = |generation, advance: f32| {
        ButtonMetrics::new(generation, move |r| {
            let insets = match r.configuration {
                [6, 3] => 22.,
                [6, 4] => 32.,
                other => panic!("unexpected face {other:?}"),
            };
            [r.title.chars().count() as f32 * advance + insets, 36., 24.]
        })
    };
    assert_eq!(engine.set_button_metrics(capture(1, 8.)), Verdict::Accepted);
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let row = &scene.item(scene.roots()[0]).unwrap().children;
    let (previous, column, next) = (row[0], row[1], row[2]);
    let pair = &scene.item(column).unwrap().children;
    let (alternate, current) = (pair[0], pair[1]);
    let check = |scene: &Snapshot, title: &str, width| {
        let frame = |id| scene.item(id).unwrap().node;
        assert_eq!(frame(current).width, width);
        assert_eq!(frame(next).x, frame(previous).width + 12. + width);
        assert_eq!(frame(alternate).height, 0.);
        assert!(scene.inert(alternate));
        let order = scene.reading_order();
        assert!(!order.contains(&alternate) && order.contains(&current));
        assert_eq!(scene.name(current).unwrap(), title);
    };
    check(&scene, "Reveal character", 150.);
    for (press, title, width) in [
        (Some(current), "Hide", 150.),
        (Some(previous), "Masquer", 190.),
        (Some(next), "Masquer", 200.),
        (None, "Masquer", 242.),
        (Some(current), "Afficher le caractère", 242.),
        (Some(current), "Masquer", 242.),
    ] {
        if let Some(node) = press {
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
        } else {
            assert_eq!(
                engine.set_button_metrics(capture(2, 10.)),
                Verdict::Accepted
            );
        }
        present(&mut engine, &mut scene);
        check(&scene, title, width);
    }
}

#[test]
fn a_measured_button_keeps_the_size_of_the_largest_title_it_names() {
    // The second button is too narrow for the long title, which wraps.
    let plan = contract::compile(
        r#"component App:
  state revealed = false
  action toggle:
    revealed = !revealed
  view:
    column align-items="flex-start":
      button (revealed ? "Hide" : "Reveal character") press=toggle
        buttonStyle="bordered" -exact-control-size="regular"
        -exact-sizing-titles=["Hide", "Reveal character"]
      button (revealed ? "Hide" : "Reveal character") width=80
        buttonStyle="bordered" -exact-control-size="regular"
        -exact-sizing-titles=["Hide", "Reveal character"]
"#,
    )
    .unwrap();
    let mut inputs = host(VIEWPORT);
    inputs.column = exact_core_plan::StyleColumn::Ios;
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, inputs).unwrap();
    engine.set_native_button_sizing(true);
    let capture = ButtonMetrics::new(1, |r| {
        assert_eq!(r.configuration, [6, 3]);
        let width = r.title.chars().count() as f32 * 7. + 23.;
        match r.width.map(|w| w as f32 / 64.) {
            Some(offered) if offered < width => [offered, 55., 24.],
            _ => [width, 35., 24.],
        }
    });
    assert_eq!(engine.set_button_metrics(capture), Verdict::Accepted);
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let root = scene.item(scene.tables().roots[0]).unwrap();
    let (node, narrow) = (root.children[0], root.children[1]);
    for title in ["Reveal character", "Hide", "Reveal character"] {
        assert_eq!(scene.name(node).unwrap(), title);
        let button = scene.item(node).unwrap().node;
        assert_eq!((button.width, button.height), (135., 35.));
        let button = scene.item(narrow).unwrap().node;
        assert_eq!((button.width, button.height), (80., 55.));
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        present(&mut engine, &mut scene);
    }
}

#[test]
fn a_button_whose_titles_are_not_all_captured_is_measured_one_way_in_every_state() {
    // The first button has the long title captured for the face that both share.
    let sizes = |title: &str, titles: &str, control: &str| {
        let plan = contract::compile(&format!(
            r#"component App:
  state label = "Reveal character"
  state titles = ["Reveal character"]
  state control = "regular"
  action rename:
    label = "Hide"
  action empty:
    titles = []
  view:
    column align-items="flex-start":
      button "Reveal character" press=empty
        buttonStyle="bordered" -exact-control-size="regular"
      button {title} press=rename
        buttonStyle="bordered" -exact-control-size={control}
        -exact-sizing-titles={titles}
"#
        ))
        .unwrap();
        let mut inputs = host(VIEWPORT);
        inputs.column = exact_core_plan::StyleColumn::Ios;
        let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, inputs).unwrap();
        engine.set_native_button_sizing(true);
        let capture = ButtonMetrics::new(1, |r| match r.title {
            "Reveal character" => [135., 35., 24.],
            _ => [f32::NAN; 3],
        });
        assert_eq!(engine.set_button_metrics(capture), Verdict::Accepted);
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        present(&mut engine, &mut scene);
        let root = scene.item(scene.tables().roots[0]).unwrap();
        let [captured, button] = [root.children[0], root.children[1]];
        let size = |scene: &Snapshot, id| {
            let frame = scene.item(id).unwrap().node;
            [frame.width, frame.height]
        };
        assert_eq!(size(&scene, captured), [135., 35.]);
        let mut sizes = vec![size(&scene, button)];
        for node in [button, captured] {
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            if let Some(revision) = engine.take_revision().unwrap() {
                scene.apply(&revision).unwrap();
                engine.acknowledge(receipt(revision.header));
            }
            sizes.push(size(&scene, button));
        }
        sizes
    };
    let regular = "\"regular\"";
    let [shared, ..] = sizes("\"Reveal character\"", "titles", regular)[..] else {
        unreachable!()
    };
    assert_ne!(shared, [135., 35.]);
    let choice = r#"(label == "Hide" ? "Hide" : "Reveal character")"#;
    let listed = r#"["Reveal character"]"#;
    for (title, titles, control, states) in [
        // A computed list, also when it empties.
        ("\"Reveal character\"", "titles", regular, 3),
        (choice, "titles", regular, 2),
        // A computed caption or size.
        ("label", listed, regular, 3),
        (choice, listed, "control", 3),
    ] {
        assert_eq!(
            sizes(title, titles, control)[..states],
            vec![shared; states],
            "{title} {titles} {control}"
        );
    }
}

#[test]
fn style_and_environment_replace_the_face_on_the_first_revision() {
    let plan = contract::compile(r#"component App:
  state phase = 0
  derive size = phase == 0 ? "small" : "regular"
  action toggle:
    phase = phase + 1
  view:
    column align-items="flex-start":
      button "Go" press=toggle buttonStyle=(phase == 2 ? "bordered" : "plain") -exact-control-size=size
      button "Go" -exact-control-size="regular"
"#).unwrap();
    let mut inputs = host(VIEWPORT);
    inputs.column = exact_core_plan::StyleColumn::Ios;
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, inputs).unwrap();
    engine.set_native_button_sizing(true);
    let capture = |generation, extra: f32| {
        ButtonMetrics::new(generation, move |r| {
            assert_eq!(r.title, "Go");
            let width = match r.configuration {
                [1, 2] => 10.,
                [6, 3] => 18.,
                [1, 3] => 22.,
                other => panic!("unexpected button {other:?}"),
            };
            [width + extra, 9. + extra, 7.]
        })
    };
    assert_eq!(engine.set_button_metrics(capture(1, 0.)), Verdict::Accepted);
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    for (style, size, width, extra) in [
        (1, 2, 10., 0.),
        (1, 3, 22., 0.),
        (6, 3, 18., 0.),
        (6, 3, 18., 4.),
    ] {
        let ack = received(&mut engine, &mut scene);
        assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
        let kids = &scene.item(scene.tables().roots[0]).unwrap().children;
        for (node, style, size, w) in [(kids[0], style, size, width), (kids[1], 0, 3, 22.)] {
            let face = scene.row::<exact_scene::ButtonFace>(node).unwrap().0;
            assert_eq!((face.style, face.control_size), (style, size));
            let frame = &scene.item(node).unwrap().node;
            assert_eq!((frame.width, frame.height), (w + extra, 9. + extra));
        }
        assert!(engine.take_revision().unwrap().is_none());
        if style == 1 {
            assert_eq!(engine.post(Event::Press { node: kids[0] }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
        } else if extra == 0. {
            assert_eq!(engine.set_button_metrics(capture(2, 4.)), Verdict::Accepted);
            assert_eq!(engine.set_button_metrics(capture(1, 40.)), Verdict::Idle);
        }
    }
}

#[test]
fn prominent_and_clear_glass_use_their_native_face_on_the_first_pass() {
    let plan = contract::compile(
        r#"component App:
  view:
    column align-items="flex-start":
      button "Go" buttonStyle="prominent-glass" -exact-control-size="small"
      button "Go" buttonStyle="prominent-glass" -exact-control-size="regular"
      button "Go" buttonStyle="prominent-glass" -exact-control-size="large"
      button "Go" buttonStyle="clear-glass" -exact-control-size="small"
      button "Go" buttonStyle="clear-glass" -exact-control-size="regular"
      button "Go" buttonStyle="clear-glass" -exact-control-size="large"
      button "Go" buttonStyle="prominent-clear-glass" -exact-control-size="small"
      button "Go" buttonStyle="prominent-clear-glass" -exact-control-size="regular"
      button "Go" buttonStyle="prominent-clear-glass" -exact-control-size="large"
"#,
    )
    .unwrap();
    let mut inputs = host(VIEWPORT);
    inputs.column = exact_core_plan::StyleColumn::Ios;
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, inputs).unwrap();
    engine.set_native_button_sizing(true);
    let measured = std::rc::Rc::new(std::cell::RefCell::new(std::collections::BTreeSet::new()));
    let seen = measured.clone();
    let face = |[style, size]: [u32; 2]| (10. * style as f32 + 2. * size as f32, 9. + size as f32);
    let metrics = ButtonMetrics::new(1, move |r| {
        seen.borrow_mut().insert(r.configuration);
        let (width, height) = face(r.configuration);
        [width, height, 7.]
    });
    assert_eq!(engine.set_button_metrics(metrics), Verdict::Accepted);
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    let ack = received(&mut engine, &mut scene);
    let kids = &scene.item(scene.tables().roots[0]).unwrap().children;
    let faces = (10..=12).flat_map(|style| (2..=4).map(move |size| [style, size]));
    assert_eq!(kids.len(), faces.clone().count());
    for (&node, configuration) in kids.iter().zip(faces.clone()) {
        let face_row = scene.row::<exact_scene::ButtonFace>(node).unwrap().0;
        assert_eq!([face_row.style, face_row.control_size], configuration);
        let frame = &scene.item(node).unwrap().node;
        assert_eq!((frame.width, frame.height), face(configuration));
    }
    assert_eq!(*measured.borrow(), faces.collect());
    assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
    assert!(engine.take_revision().unwrap().is_none());
}

#[cfg(exact_canvas_images)]
#[test]
fn the_first_pass_sees_symbol_dimensions_without_image_feedback() {
    let plan = contract::compile(
        r#"component App:
  view:
    column align-items="flex-start":
      button aria-label="Favorite" -exact-control-size="small":
        image "symbol:star-fill"
      button buttonStyle="bordered" -exact-control-size="large":
        image "symbol:star-fill"
        text "Save"
"#,
    )
    .unwrap();
    let mut inputs = host(VIEWPORT);
    inputs.column = exact_core_plan::StyleColumn::Ios;
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, inputs).unwrap();
    engine.set_native_button_sizing(true);
    let metrics = ButtonMetrics::with_symbols(
        1,
        |r| {
            assert_eq!(r.symbol, [11 * 64, 13 * 64]);
            match (r.configuration, r.title) {
                ([1, 2], "") => [15., 17., 17.],
                ([6, 4], "Save") => [40., 20., 16.],
                _ => panic!("unexpected caption"),
            }
        },
        |name| (name == "star-fill").then_some((11., 13.)),
    );
    assert_eq!(engine.set_button_metrics(metrics), Verdict::Accepted);
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    let ack = received(&mut engine, &mut scene);
    let kids = &scene.item(scene.tables().roots[0]).unwrap().children;
    for (node, size) in [(kids[0], (15., 17.)), (kids[1], (40., 20.))] {
        let frame = &scene.item(node).unwrap().node;
        assert_eq!((frame.width, frame.height), size);
    }
    assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
    assert!(engine.take_revision().unwrap().is_none());
}

#[cfg(exact_native)]
#[test]
fn button_face_border_radius_zero_child_text_and_blank_prefix_updates() {
    use exact_scene::ButtonFace;

    // Multi-line line-clamp on a native button's child <text> is refused at compile time.
    let err = contract::compile(
        "component App:\n  view:\n    button appearance=\"auto\":\n      text \"Long title\" line-clamp=2\n",
    )
    .unwrap_err();
    assert!(err.message.contains("line-clamp"), "{err:?}");

    // Corner-style and border-radius exclude pre-captured ButtonMetrics.
    let child_plan = contract::compile(
        r#"component App
  state prefix = false
  state aligned = true
  action flip
    prefix = !prefix
    aligned = !aligned
  view
    column width="100%" height="100%"
      button appearance="auto" buttonStyle="glass" -exact-corner-style="capsule" border-radius=0 -exact-control-size="large" press=flip
        text "Sharp"
      button appearance="auto" width=200 height=44
        text "ChildFace" text-align=(aligned ? "start" : "end") line-clamp=1
      button appearance="auto" width=200 height=44
        text (prefix ? "Pre" : "")
        image "symbol:sf/star"
        text "Save"
"#,
    )
    .unwrap();
    assert!(!exact_core_plan::needs_button_metrics(&child_plan));

    let mut inputs = host(VIEWPORT);
    inputs.column = exact_core_plan::StyleColumn::Ios;
    let mut engine = exact_core_engine::CoreEngine::new(&child_plan, 1, inputs).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    let ack = received(&mut engine, &mut scene);
    let root = scene.tables().roots[0];
    let buttons = &scene.item(root).unwrap().children;
    let (sharp, child_face, prefix_btn) = (buttons[0], buttons[1], buttons[2]);

    // Uniform border-radius=0 takes precedence over -exact-corner-style="capsule".
    let sharp_face = scene.row::<ButtonFace>(sharp).unwrap().0;
    assert_eq!(sharp_face.corner_style, 6);
    assert_eq!(sharp_face.corner_radius, 0.0);
    assert_ne!(sharp_face.flags & (1 << 5), 0);

    // Child <text> text-align & line-clamp project into ButtonFace.
    let cf = scene.row::<ButtonFace>(child_face).unwrap().0;
    assert_eq!(cf.text_align, 1);
    assert_eq!(cf.line_break, 1);

    // Blank leading <text> before <image> does not force trailing image_placement.
    assert!(scene.row::<ButtonFace>(prefix_btn).is_none());

    // Flipping state updates both child-text alignment and trailing image placement in place.
    assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
    assert_eq!(engine.post(Event::Press { node: sharp }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    let _ = received(&mut engine, &mut scene);
    let cf2 = scene.row::<ButtonFace>(child_face).unwrap().0;
    assert_eq!(cf2.text_align, 2);
    let pf2 = scene.row::<ButtonFace>(prefix_btn).unwrap().0;
    assert_eq!(pf2.image_placement, 2);
}
