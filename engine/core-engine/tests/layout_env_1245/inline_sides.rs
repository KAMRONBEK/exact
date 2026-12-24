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
