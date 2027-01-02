use super::*;

#[test]
fn bound_svg_path_changes_on_a_retained_node_and_clears_bad_data() {
    use base64::Engine as _;
    let plan = contract::compile(
        r#"component App:
  state d = "M0 0 L3 4"
  state r = 4
  action update():
    r = r + 1
    d = (d == "M0 0 L3 4" ? "M0 0 L7 8" : "M0 0 L3 4 Q")
  view:
    column:
      svg width=40 height=40 viewBox="0 0 100 100":
        path d=d fill="gray" testId="line"
        polygon points=`0 1 ${r} 3 4 5` fill="red" testId="polygon"
        polyline points=`0 1 ${r} 3 4 5` stroke="green" testId="polyline"
        line x1=2 y1=r x2=(r+2) y2=9 stroke="blue" testId="segment"
        circle cx=(r - 7) cy=8 r=r fill="green" testId="moving"
        ellipse cx=4 cy=r rx=2 ry=(6 - r) fill="red" testId="oval"
        rect width=(r + 96.5) height=20 stroke="red" testId="outline"
        rect width=(r + 96.1) height=20 stroke="red" testId="fraction"
        rect width=9 height=r testId="height"
        rect x=(r - 8) y=3 rx=r width=(r + 4) height=6 fill="red" testId="box"
        circle cx=20 cy=20 r=r stroke="gray" stroke-width=(r + 2) stroke-opacity=(r == 4 ? 0.4 : 1) testId="point"
        circle r=40 stroke="gray" stroke-dasharray=252 stroke-dashoffset=(r - 9) testId="ring"
      button "Change" press=update testId="bump"
"#,
    )
    .unwrap();
    let host = HostInputs {
        viewport: Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        },
        platform: Box::new(FixedMeasure),
        column: StyleColumn::Web,
    };
    let mut engine = CoreEngine::new(plan, 1, host).unwrap();
    let mut snapshot = Snapshot::default();
    engine.open("/").unwrap();

    apply_next(&mut engine, &mut snapshot);
    let Ok(Answered::Node(Some(line))) = engine.sync(Question::Find {
        test_id: "line".into(),
    }) else {
        panic!("no line")
    };
    let Ok(Answered::Node(Some(button))) = engine.sync(Question::Find {
        test_id: "bump".into(),
    }) else {
        panic!("no button")
    };
    let Ok(Answered::Node(Some(point))) = engine.sync(Question::Find {
        test_id: "point".into(),
    }) else {
        panic!("no point")
    };
    for (i, d) in ["M0 0 L3 4", "M0 0 L7 8", ""].iter().enumerate() {
        if i != 0 {
            assert_eq!(engine.post(Event::Press { node: button }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(&mut engine, &mut snapshot);
        }
        let (_, payload) = snapshot
            .row::<exact_scene::VectorPaint>(line)
            .expect("path");
        let (circle, _) = snapshot
            .row::<exact_scene::VectorPaint>(point)
            .expect("point");
        let r = 4 + i;
        for (name, path) in [
            ("polygon", format!("M0 1 L{r} 3 L4 5 Z")),
            ("polyline", format!("M0 1 L{r} 3 L4 5")),
            ("segment", format!("M2 {r} L{} 9", r + 2)),
        ] {
            let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find {
                test_id: name.into(),
            }) else {
                panic!("{name}")
            };
            let (_, wire) = snapshot.row::<exact_scene::VectorPaint>(node).unwrap();
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(wire)
                .unwrap();
            assert_eq!(
                bytes,
                exact_vector::lower::path_wire(&path).unwrap(),
                "{name} at step {i}"
            );
        }
        let size = r as f32;
        for (name, tag, values) in [
            ("moving", 2, vec![size - 7., 8., size, size]),
            ("oval", 2, vec![4., size, 2., 6. - size]),
            ("outline", 3, vec![0., 0., size + 96.5, 20., 0., 0.]),
            ("fraction", 3, vec![0., 0., size + 96.1, 20., 0., 0.]),
            ("height", 3, vec![0., 0., 9., size, 0., 0.]),
            (
                "box",
                3,
                vec![size - 8., 3., size + 4., 6., (size + 4.) / 2., 3.],
            ),
        ] {
            let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find {
                test_id: name.into(),
            }) else {
                panic!("{name}")
            };
            let (_, wire) = snapshot.row::<exact_scene::VectorPaint>(node).unwrap();
            if name == "oval" && size == 6. {
                assert!(wire.is_empty(), "a zero radius clears the path");
                continue;
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(wire)
                .unwrap();
            assert_eq!(bytes.get(24), Some(&tag), "{name} at step {i}");
            let coordinates = bytes[27..]
                .chunks_exact(4)
                .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
                .collect::<Vec<_>>();
            assert_eq!(coordinates, values, "{name} at step {i}");
        }
        let Ok(Answered::Node(Some(ring))) = engine.sync(Question::Find {
            test_id: "ring".into(),
        }) else {
            panic!("no ring")
        };
        let (ring, _) = snapshot.row::<exact_scene::VectorPaint>(ring).unwrap();
        assert_eq!((ring.dash_offset, circle.dash_offset), (i as f32 - 5., 0.));
        assert_eq!(circle.radius, 4. + i as f32);
        assert_eq!(circle.stroke_width, 6. + i as f32);
        assert_eq!(circle.stroke_opacity, if i == 0 { 0.4 } else { 1. });
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(payload)
            .unwrap();
        assert_eq!(
            bytes,
            exact_vector::lower::path_wire(d).unwrap_or_default(),
            "{i}"
        );
    }
}

/// The text after the `;` is the dash list. Without one the stroke is solid.
#[test]
fn a_bound_dash_list_follows_the_outline_in_the_text_of_its_row() {
    use base64::Engine as _;
    let source = r#"component App:
  state step = 0
  state rings: string[5] = ["25 100", "0 100", "100 100", "-1 100", "NaN 100"]
  state boxes: string[5] = ["9 5", "9PX, 5px,2", "none", "0 0", "4 2,"]
  action update():
    step = step + 1
  view:
    column:
      svg width=40 height=40 viewBox="0 0 100 100" fill="none" stroke="red":
        circle r=40 pathLength=100 stroke-dasharray=(rings.at(step) ?? "") testId="ring"
        rect width=(step + 9) height=9 stroke-dasharray=(boxes.at(step) ?? "") testId="box"
        line x2=9 stroke-dasharray=(step - 2) testId="number"
        line x2=9 stroke-dasharray=(step == 0 ? "4" : "none") testId="choice"
        line x2=9 stroke-dasharray="4 2" testId="literal"
        line x2=9 stroke-dasharray=4 testId="literal-number"
      button "Change" press=update testId="bump"
"#;
    let plan = contract::compile(source).unwrap();
    let host = HostInputs {
        viewport: Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        },
        platform: Box::new(FixedMeasure),
        column: StyleColumn::Web,
    };
    let mut engine = CoreEngine::new(plan, 1, host).unwrap();
    let mut snapshot = Snapshot::default();
    engine.open("/").unwrap();
    apply_next(&mut engine, &mut snapshot);
    for (step, expected) in [
        ["25 100", "9 5", "", "4 4"],
        ["0 100", "9 5 2 9 5 2", "", ""],
        ["100 100", "", "", ""],
        ["", "", "1 1", ""],
        ["", "", "2 2", ""],
    ]
    .into_iter()
    .enumerate()
    {
        let mut node = |name: &str| match engine.sync(Question::Find {
            test_id: name.into(),
        }) {
            Ok(Answered::Node(Some(node))) => node,
            _ => panic!("{name}"),
        };
        for (name, dashes) in [
            "ring",
            "box",
            "number",
            "choice",
            "literal",
            "literal-number",
        ]
        .into_iter()
        .zip(expected.into_iter().chain(["", ""]))
        {
            let (_, text) = snapshot
                .row::<exact_scene::VectorPaint>(node(name))
                .unwrap();
            let (outline, list) = text.split_once(';').unwrap_or((text, ""));
            assert_eq!(list, dashes, "{name} at step {step}");
            let outline = base64::engine::general_purpose::STANDARD
                .decode(outline)
                .unwrap();
            // Only the rect has an outline of its own beside the catalogue's.
            assert_eq!(outline.is_empty(), name != "box", "{name}");
        }
        let button = node("bump");
        assert_eq!(engine.post(Event::Press { node: button }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut snapshot);
    }
}

#[cfg(any(exact_names_issuers, exact_android_diagnostics))]
#[test]
fn a_drawing_over_the_limit_is_named_once_in_the_development_log() {
    let at_limit = format!("M0 0{}", "h1".repeat(16_383));
    let source = format!(
        r#"component App:
  state d = "M0 0"
  action long():
    d = "{at_limit}h1"
  action short():
    d = "{at_limit}"
  view:
    column:
      svg width=40 height=40 viewBox="0 0 100 100":
        path d=d stroke="gray" testId="code"
      button "Long" press=long testId="long"
      button "Short" press=short testId="short"
"#
    );
    let mut engine = uikit_engine(contract::compile(&source).unwrap());
    let mut snapshot = Snapshot::default();
    apply_next(&mut engine, &mut snapshot);
    for (button, logged) in [
        ("short", false),
        ("long", true),
        ("short", false),
        ("long", false),
    ] {
        let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find {
            test_id: button.into(),
        }) else {
            panic!("no {button}")
        };
        engine.post(Event::Press { node });
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut snapshot);
        if logged {
            let line = engine.next_limit().unwrap();
            assert!(
                line.contains("path `code`") && line.contains("16384 segments"),
                "{line}"
            );
        }
        assert_eq!(engine.next_limit(), None);
    }
}

#[cfg(any(exact_names_issuers, exact_android_diagnostics))]
#[test]
fn only_bound_outlines_refused_for_size_report_a_limit() {
    // After each close, the next line starts a new subpath with an implicit move.
    let compact = format!("M0 0{}", "h1v1h-1z".repeat(3_277));
    let source = format!(
        r#"component App:
  state closed = "{compact}"
  state broken = "M0 0{valid}Q"
  state points = "{points}"
  state full = "{full}"
  state over = "{full} "
  view:
    svg width=40 height=40 viewBox="0 0 100 100" stroke="gray":
      path d="M0 0{literal}" testId="baked"
      path d=broken testId="syntax"
      path d=closed testId="compact"
      polygon points=points testId="closed"
      polyline points=points testId="open"
      path d=full testId="full"
      path d=over testId="bytes"
"#,
        valid = " L1 1".repeat(1_000),
        literal = "h1".repeat(16_384),
        points = "0 0 ".repeat(16_385),
        full = format!("M0 0L1 1{}", " ".repeat(524_288 - 8)),
    );
    let plan = contract::compile(&source).unwrap();
    exact_vector::bake_uikit(&plan).unwrap();
    let mut engine = uikit_engine(plan);
    let mut snapshot = Snapshot::default();
    apply_next(&mut engine, &mut snapshot);
    let lines: Vec<_> = std::iter::from_fn(|| engine.next_limit()).take(5).collect();
    for (id, drawn) in [
        ("syntax", false),
        ("compact", false),
        ("closed", false),
        ("open", false),
        ("full", true),
        ("bytes", false),
    ] {
        let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find { test_id: id.into() })
        else {
            panic!("no {id}")
        };
        let (_, outline) = snapshot.row::<exact_scene::VectorPaint>(node).unwrap();
        assert_eq!(!outline.is_empty(), drawn, "{id}");
    }
    for (shape, limit) in [
        ("path `compact`", "16384 segments"),
        ("polygon `closed`", "16384 segments"),
        ("polyline `open`", "16384 segments"),
        ("path `bytes`", "512 KiB"),
    ] {
        let line = lines
            .iter()
            .find(|l| l.contains(shape))
            .unwrap_or_else(|| panic!("missing {shape} in {lines:?}"));
        assert!(line.contains(limit), "{line}");
        assert_ne!(line.contains("segments"), line.contains("KiB"), "{line}");
    }
    assert_eq!(lines.len(), 4, "{lines:?}");
}
