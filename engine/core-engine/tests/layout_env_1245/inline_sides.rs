use super::*;

#[test]
fn inline_sides_follow_the_nearest_direction_after_a_press() {
    let plan = compile(
        r#"
style Edges:
  padding-inline-start=12
  padding-inline-end=4
  margin-inline-start=7
  margin-inline-end=3

component App:
  state flip = false
  action reverse:
    flip = !flip
  view:
    column width=200:
      column direction=(flip ? "rtl" : "ltr"):
        column class=Edges testId="outer":
          view height=10 testId="content"
        column direction=(flip ? "ltr" : "rtl"):
          column padding-inline="16px 8px" margin-inline=(flip ? "2px 6px" : "5px 9px") testId="inner":
            view height=10 testId="nested"
          view position="relative" height=20:
            view position="absolute" inset-inline-start="10%" top=0 width=16 height=8 testId="start"
            view position="absolute" inset-inline-end=8 direction=(flip ? "rtl" : "ltr") top=10 width=16 height=8 testId="end"
      button "Reverse" press=reverse testId="toggle"
"#,
    );
    let mut engine = CoreEngine::new(&plan, 1, host(sample_at(200., 160.).viewport())).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    // Chrome rectangles for the same tree. Using the root's direction leaves
    // the nested margins, padding and start offset on the wrong side.
    let ltr = [
        (7, 0, 190, 10),
        (19, 0, 174, 10),
        (9, 10, 186, 10),
        (17, 10, 162, 10),
        (164, 20, 16, 8),
        (176, 30, 16, 8),
    ];
    let rtl = [
        (3, 0, 190, 10),
        (7, 0, 174, 10),
        (2, 10, 192, 10),
        (18, 10, 168, 10),
        (20, 20, 16, 8),
        (8, 30, 16, 8),
    ];
    for (step, expected) in [ltr, rtl, ltr].into_iter().enumerate() {
        if step != 0 {
            let node = node_id(&mut engine, "toggle");
            assert_eq!(
                engine.post(exact_engine_api::Event::Press { node }),
                Verdict::Queued
            );
            assert_eq!(engine.run(), Verdict::Accepted);
        }
        sync_snapshot(&mut engine, &mut scene);
        for (name, (x, y, w, h)) in ["outer", "content", "inner", "nested", "start", "end"]
            .into_iter()
            .zip(expected)
        {
            let mut id = node_id(&mut engine, name);
            let mut n = scene.item(id).unwrap().node;
            while let Some(parent) = scene.parent(id) {
                let p = scene.item(parent).unwrap().node;
                n.x += p.x;
                n.y += p.y;
                id = parent;
            }
            assert_eq!(
                (n.x, n.y, n.width, n.height),
                (x as f32, y as f32, w as f32, h as f32),
                "{name}, press {step}"
            );
        }
    }
}

/// A box that reaches into the safe area at the side takes as much of a row or column that is as
/// wide as its content as the same box that does not (LLP 1123 D4).
#[test]
fn reaching_into_the_side_keeps_the_width_of_what_is_around() {
    for side in ["left", "right"] {
        for around in ["row", "column"] {
            for item in [
                "width=50",
                "min-width=50",
                "flex=1",
                "max-width=40",
                "width=\"100%\"",
                "padding-SIDE=\"var(--exact-safe-area-inset-SIDE)\"",
                "",
            ] {
                let item = item.replace("SIDE", side);
                let end = side == "right";
                let peer = r#"view testId="peer" width=30 height=10"#;
                let [pack, first, last] = if end {
                    [r#"justify-content="flex-end""#, peer, ""]
                } else {
                    ["", "", peer]
                };
                let source = format!(
                    r#"
routes nav
  home "/"
component App
  state on = false
  action toggle
    on = !on
  view
    main viewport-fit="cover" width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=`${{e.id}}` position="absolute" inset=0 testId="page"
          button "T" press=toggle testId="toggle" height=10
          row {pack}
            row testId="outer"
              {first}
              {around} testId="around"
                column {item} testId="item" -exact-safe-area-ignore=(on ? "container {side}" : "none")
                  view width=30 height=10
              {last}
"#
                );
                let at = format!("{side} {around} {item}");
                let sample = sample_at(402., 874.);
                let mut engine =
                    CoreEngine::new(&compile(&source), 1, host(sample.viewport())).unwrap();
                engine.open("/").unwrap();
                let mut scene = Snapshot::default();
                sync_snapshot(&mut engine, &mut scene);
                let page = mounted(&mut engine, &scene, "page");
                let mut owner = |engine: &mut CoreEngine, scene: &mut Snapshot, by: f32| {
                    let [left, right] = if end { [0., by] } else { [by, 0.] };
                    let safe_area = SafeAreaInsets {
                        left,
                        right,
                        ..Default::default()
                    };
                    let sample = OwnerSample {
                        width: 402.,
                        height: 874.,
                        cover: 0,
                        safe_area,
                    };
                    engine.update_owner_with_keyboard(page, Some(sample), 0.);
                    sync_snapshot(engine, scene);
                };
                let read = |engine: &mut CoreEngine, scene: &Snapshot| {
                    ["outer", "around", "peer", "item"].map(|id| node_frame(engine, scene, id))
                };
                owner(&mut engine, &mut scene, 20.);
                let plain = read(&mut engine, &scene);
                for _ in 0..2 {
                    inspector::press(&mut engine, &mut scene, "toggle");
                    let reaches = read(&mut engine, &scene);
                    assert_eq!(reaches[..3], plain[..3], "{at}");
                    assert!(reaches[3].2 > plain[3].2, "{at}");
                    owner(&mut engine, &mut scene, 0.);
                    owner(&mut engine, &mut scene, 20.);
                    assert_eq!(read(&mut engine, &scene), reaches, "{at}");
                    inspector::press(&mut engine, &mut scene, "toggle");
                    assert_eq!(read(&mut engine, &scene), plain, "{at}");
                }
            }
        }
    }
}
