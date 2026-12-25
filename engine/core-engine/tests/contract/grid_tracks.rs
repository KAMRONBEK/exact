use super::*;

#[test]
fn a_grid_repeat_with_a_min_minimum_fits_columns_to_its_width() {
    let mut engine = open_grid(
        r#"component App:
  view:
    column:
      view display="grid" width=320 grid-template-columns="repeat(auto-fit, minmax(min(100%, 140px), 1fr))":
        view height=20
        view height=20
        view height=20
      view display="grid" width=100 grid-template-columns="repeat(auto-fit, minmax(min(100%, 140px), 1fr))":
        view height=20
"#,
    );
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let root = scene.item(scene.tables().roots[0]).unwrap();
    let cells = |grid: u32| {
        let grid = scene.item(grid).unwrap();
        grid.children
            .iter()
            .map(|&c| {
                let cell = &scene.item(c).unwrap().node;
                (cell.x, cell.y, cell.width)
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        cells(root.children[0]),
        [(0., 0., 160.), (160., 0., 160.), (0., 20., 160.)]
    );
    assert_eq!(cells(root.children[1]), [(0., 0., 100.)]);
}

fn open_grid(source: &str) -> exact_core_engine::CoreEngine {
    let plan = contract::compile(source).unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    engine
}

fn toggle(engine: &mut impl Engine, scene: &Snapshot) {
    let node = scene.item(scene.tables().roots[0]).unwrap().children[1];
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
}

#[test]
fn a_scroll_view_keeps_its_last_result_above_a_growing_footer() {
    use exact_engine_api::{Cause, ScrollMotion};
    let mut engine = open_grid(
        r#"component App:
  state more = false
  action toggle:
    more = !more
  view:
    column:
      view display="grid" width=200 height=120 grid-template-rows="minmax(0, 1fr) max-content":
        scroll min-height=0:
          view height=280
          text "Last result" height=20
        text (more ? "Review every result before saving" : "Review") font-size=20 line-height="20px"
      button "Toggle" press=toggle
"#,
    );
    let mut scene = Snapshot::default();
    for (step, height) in [100., 80., 100.].into_iter().enumerate() {
        if step != 0 {
            toggle(&mut engine, &scene);
        }
        present(&mut engine, &mut scene);
        let grid = scene.item(scene.tables().roots[0]).unwrap().children[0];
        let cells = &scene.item(grid).unwrap().children;
        let scroll = scene.item(cells[0]).unwrap();
        let footer = &scene.item(cells[1]).unwrap().node;
        assert_eq!((scroll.node.y, scroll.node.height), (0., height));
        assert_eq!((footer.y, footer.height), (height, 120. - height));
        let last = &scene.item(scroll.children[1]).unwrap().node;
        assert_eq!((last.y, last.height), (280., 20.));
        let end = Event::Scroll {
            node: cells[0],
            motion: ScrollMotion::End,
            position: None,
        };
        assert_eq!(engine.post(end), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        let Cause::Event(Event::Scroll {
            position: Some(at), ..
        }) = engine.turns(0).last().unwrap().cause
        else {
            panic!("missing scroll position");
        };
        assert_eq!(at.offset, at.maximum);
        assert_eq!(at.offset, f64::from(last.y + last.height - footer.y));
    }
}

#[test]
fn editing_one_grid_axis_matches_a_fresh_layout() {
    let source = r#"component App:
  state more = false
  action toggle:
    more = !more
  view:
    column:
      view display="grid" width=200 height=120 grid-template-columns="80px 1fr" grid-template-rows=(more ? "1fr 3fr" : "repeat(auto-fill, 50px)"):
        view
        view
        view
        view
      button "Toggle" press=toggle
"#;
    let frames = |engine: &mut exact_core_engine::CoreEngine, scene: &mut Snapshot| {
        present(engine, scene);
        let grid = scene.item(scene.tables().roots[0]).unwrap().children[0];
        scene
            .item(grid)
            .unwrap()
            .children
            .iter()
            .map(|&id| {
                let n = &scene.item(id).unwrap().node;
                [n.x, n.y, n.width, n.height]
            })
            .collect::<Vec<_>>()
    };
    let mut engine = open_grid(source);
    let mut scene = Snapshot::default();
    let first = frames(&mut engine, &mut scene);
    assert_eq!(first[3], [80., 50., 120., 50.]);
    toggle(&mut engine, &scene);
    let edited = frames(&mut engine, &mut scene);
    assert_eq!(edited[3], [80., 30., 120., 90.]);
    let mut fresh = open_grid(&source.replace("more = false", "more = true"));
    assert_eq!(edited, frames(&mut fresh, &mut Snapshot::default()));
    toggle(&mut engine, &scene);
    assert_eq!(first, frames(&mut engine, &mut scene));
}

/// The named boxes under `parent` in reading order, each with its place on the page.
fn places(scene: &Snapshot, parent: u32) -> Vec<(String, f32, f32)> {
    let children = &scene.item(parent).unwrap().children;
    let named = |&id: &u32| {
        let node = &scene.item(id).unwrap().node;
        (scene.name(id).unwrap().to_string(), node.x, node.y)
    };
    children.iter().map(named).collect()
}

fn named(rows: &[(&str, f32, f32)]) -> Vec<(String, f32, f32)> {
    rows.iter().map(|&(s, x, y)| (s.into(), x, y)).collect()
}

#[test]
fn order_moves_flex_and_grid_items_and_keeps_their_reading_order() {
    let source = r#"component App:
  state above = true
  state rank = 3
  action flip:
    above = !above
    rank = -2
  view:
    column width=300:
      column:
        text "Title" height=20
        text "Source" height=10 order=(above ? -1 : 0)
        text "Date" height=10
      view display="grid" grid-template-columns="100px 100px 100px":
        text "One" height=20 order=rank
        text "Two" height=20
        text "Three" height=20 order=1
      box:
        text "Block" height=20
        text "Later" height=20 order=-1
      button "Flip" press=flip
"#;
    let plan = contract::compile(source).unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    for flipped in [false, true] {
        present(&mut engine, &mut scene);
        let boxes = &scene.item(scene.tables().roots[0]).unwrap().children;
        let (stack, grid) = if flipped {
            ([0., 20., 30.], [0., 100., 200.])
        } else {
            ([10., 0., 30.], [200., 0., 100.])
        };
        assert_eq!(
            places(&scene, boxes[0]),
            named(&[
                ("Title", 0., stack[0]),
                ("Source", 0., stack[1]),
                ("Date", 0., stack[2])
            ])
        );
        assert_eq!(
            places(&scene, boxes[1]),
            named(&[
                ("One", grid[0], 0.),
                ("Two", grid[1], 0.),
                ("Three", grid[2], 0.)
            ])
        );
        // Block layout has no `order` (CSS Display 3).
        assert_eq!(
            places(&scene, boxes[2]),
            named(&[("Block", 0., 0.), ("Later", 0., 20.)])
        );
        let node = boxes[3];
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
    }
}
