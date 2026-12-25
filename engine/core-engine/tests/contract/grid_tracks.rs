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
