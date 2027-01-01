use super::*;
use exact_scene::ScrollPolicy;

#[test]
fn bottom_bar_insets_its_own_list_in_the_same_revision() {
    let source = r##"
component App:
  state step = 0
  action next:
    step = (step + 1) % 5
  view:
    main height="100%" interactive-widget="resizes-content":
      button "Change" testId="next" press=next
      row height=330:
        scroll id=(step == 0 ? "books" : "detail-books") testId="rail" width="28%":
          text "Shelf" height=500
        column position="relative" flex=1 min-width=0:
          row flex=1 min-height=0:
            list id=(step == 0 ? "books" : "detail-books") testId="books" listStyle="inset-grouped" min-width=1 flex=1 min-height=0:
              section:
                for n in range(20) key=n:
                  row:
                    text `Book ${n}`
            text "A–Z"
          if step != 4:
            column testId="review" position="absolute" left=0 right=0 bottom=0 padding=12 display=(step == 3 ? "none" : "flex"):
              -exact-scroll-content-inset=(step == 0 ? "bottom #books 8px" : "bottom #detail-books 8px")
              text "Review your selection" font-size=(step == 2 ? 32 : 16)
              if step == 0:
                text "Continue"
"##;
    let plan = compile(source);
    let mut engine = CoreEngine::new(&plan, 1, host(sample_at(402., 874.).viewport())).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    let books = node_id(&mut engine, "books");
    let rail = node_id(&mut engine, "rail");
    let node = node_id(&mut engine, "next");
    let sidebar = node_frame(&mut engine, &scene, "rail");
    for step in 0..=5 {
        if step > 0 {
            engine.post(exact_engine_api::Event::Press { node });
            assert_eq!(engine.run(), Verdict::Accepted);
            sync_snapshot(&mut engine, &mut scene);
        }
        assert_eq!(sidebar, node_frame(&mut engine, &scene, "rail"));
        assert!(scene.row::<ScrollPolicy>(rail).is_none());
        let policy = scene.row::<ScrollPolicy>(books);
        if matches!(step, 3 | 4) {
            assert!(policy.is_none());
        } else {
            let (_, y, _, height) = node_frame(&mut engine, &scene, "review");
            assert_eq!(height, [56., 40., 88., 0., 0., 56.][step]);
            assert_eq!(y + height, 330.);
            let (row, _) = policy.unwrap();
            assert_eq!(
                (row.content_bottom, row.vertical_bottom),
                (height + 8., height)
            );
        }
    }
}

#[test]
fn withdrawing_a_bar_restores_the_ports_own_margins() {
    let plan = compile(
        r##"
component App:
  state shown = true
  action toggle:
    shown = !shown
  view:
    column position="relative" height=200:
      button "Toggle" press=toggle testId="toggle"
      scroll id="page" testId="page" flex=1 -exact-scroll-content-inset="3px" -exact-scroll-vertical-indicator-insets="5px":
        text "Content" height=600
      if shown:
        row position="absolute" bottom=0 height=40 -exact-scroll-content-inset="bottom #page"
        row position="absolute" bottom=0 height=32 -exact-scroll-content-inset="bottom #page 12px"
"##,
    );
    let mut engine = CoreEngine::new(&plan, 1, host(sample_at(402., 874.).viewport())).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    let port = node_id(&mut engine, "page");
    let node = node_id(&mut engine, "toggle");
    let margins = |scene: &Snapshot| {
        let (p, _) = scene.row::<ScrollPolicy>(port).unwrap();
        (
            p.content_top,
            p.content_bottom,
            p.vertical_top,
            p.vertical_bottom,
        )
    };
    assert_eq!(margins(&scene), (3., 47., 5., 45.));
    engine.post(exact_engine_api::Event::Press { node });
    assert_eq!(engine.run(), Verdict::Accepted);
    sync_snapshot(&mut engine, &mut scene);
    assert_eq!(margins(&scene), (3., 3., 5., 5.));
}

#[test]
fn sheet_reserves_the_bar_inside_the_safe_area_and_above_the_keyboard() {
    let plan = compile(
        r##"
routes nav:
  home "/"
    sheet "/sheet" modal
component App:
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back" width="100%" height="100%" interactive-widget="resizes-content":
      for e in stack(nav) key=e.id:
        if e.name == "sheet":
          column testId="sheet" navigationKey=`${e.id}` navigationScroll="list" position="absolute" inset=0:
            scroll testId="list" id="list" flex=1 min-height=0:
              column height=1200
            row testId="bar" position="absolute" left=0 right=0 bottom=0 height=48 -exact-scroll-content-inset="bottom #list":
              text "Done"
        else:
          column navigationKey=`${e.id}` position="absolute" inset=0:
            scroll id="list" testId="covered" flex=1
"##,
    );
    let mut engine = CoreEngine::new(&plan, 1, host(sample_at(951., 669.).viewport())).unwrap();
    engine.open("/sheet").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    let sheet = mounted(&mut engine, &scene, "sheet");
    let list = node_id(&mut engine, "list");
    let covered = node_id(&mut engine, "covered");
    let report = OwnerSample {
        width: 402.,
        height: 470.,
        cover: 0,
        safe_area: SafeAreaInsets {
            bottom: 34.,
            ..Default::default()
        },
    };
    for (keyboard, edge) in [(None, 436.), (Some(190.), 280.), (None, 436.)] {
        assert_eq!(
            engine.update_controller(sheet, report, keyboard, [16., 16.]),
            Verdict::Accepted
        );
        sync_snapshot(&mut engine, &mut scene);
        assert_eq!(
            node_frame(&mut engine, &scene, "list"),
            (0., 0., 402., edge)
        );
        assert_eq!(
            node_frame(&mut engine, &scene, "bar"),
            (0., edge - 48., 402., 48.)
        );
        assert!(scene.row::<ScrollPolicy>(covered).is_none());
        let (policy, _) = scene.row::<ScrollPolicy>(list).unwrap();
        assert_eq!((policy.content_bottom, policy.vertical_bottom), (48., 48.));
        let terms = engine.scroll_terms(scene.header.revision, list).unwrap();
        assert_eq!(terms.keyboard.bottom, 0.);
    }
}

#[test]
fn switching_a_mounted_bar_releases_its_previous_sibling() {
    let plan = compile(
        r##"
component App:
  state compact = true
  action toggle:
    compact = !compact
  view:
    column position="relative" height=330:
      button "Toggle" press=toggle testId="toggle"
      scroll id="books" testId="books" flex=1 -exact-scroll-content-inset="3px"
      scroll id="detail-books" testId="detail" flex=1
      column testId="bar" position="absolute" bottom=0 height=40:
        -exact-scroll-content-inset=(compact ? "bottom #books 8px" : "bottom #detail-books 8px")
        text "Review"
"##,
    );
    let mut engine = CoreEngine::new(&plan, 1, host(sample_at(402., 874.).viewport())).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    let books = node_id(&mut engine, "books");
    let detail = node_id(&mut engine, "detail");
    let bar = node_id(&mut engine, "bar");
    let node = node_id(&mut engine, "toggle");
    for compact in [false, true] {
        engine.post(exact_engine_api::Event::Press { node });
        assert_eq!(engine.run(), Verdict::Accepted);
        sync_snapshot(&mut engine, &mut scene);
        assert_eq!(node_id(&mut engine, "bar"), bar);
        let edges = |id| {
            scene
                .row::<ScrollPolicy>(id)
                .map(|(p, _)| (p.content_bottom, p.vertical_bottom))
        };
        assert_eq!(
            edges(books),
            Some(if compact { (51., 40.) } else { (3., 0.) })
        );
        assert_eq!(edges(detail), (!compact).then_some((48., 40.)));
    }
}

#[test]
fn a_duplicate_inside_the_pane_suspends_the_reservation() {
    let plan = compile(
        r##"
component App:
  state duplicate = false
  action toggle:
    duplicate = !duplicate
  view:
    column position="relative" height=320:
      button "Toggle" press=toggle testId="toggle"
      row flex=1:
        column flex=1:
          scroll id="results" testId="results" flex=1
        if duplicate:
          scroll id="results" testId="other" width=50
      row position="absolute" bottom=0 height=40 -exact-scroll-content-inset="bottom #results 8px"
"##,
    );
    let mut engine = CoreEngine::new(&plan, 1, host(sample_at(402., 874.).viewport())).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    let port = node_id(&mut engine, "results");
    let node = node_id(&mut engine, "toggle");
    for duplicate in [true, false] {
        engine.post(exact_engine_api::Event::Press { node });
        assert_eq!(engine.run(), Verdict::Accepted);
        sync_snapshot(&mut engine, &mut scene);
        let policy = scene.row::<ScrollPolicy>(port);
        if duplicate {
            assert!(policy.is_none());
            let other = node_id(&mut engine, "other");
            assert!(scene.row::<ScrollPolicy>(other).is_none());
        } else {
            let (p, _) = policy.unwrap();
            assert_eq!((p.content_bottom, p.vertical_bottom), (48., 40.));
        }
    }
}

#[test]
fn a_nested_visit_neither_claims_nor_blocks_the_reservation() {
    let plan = compile(
        r##"
component App:
  state duplicate = false
  action toggle:
    duplicate = !duplicate
  view:
    column position="relative" height=320:
      button "Toggle" press=toggle testId="toggle"
      scroll id="books" testId="books" flex=1
      column display="none" id=(duplicate ? "books" : "")
      column navigationKey="2":
        scroll id="books" testId="inner" height=40
        scroll id="detail" testId="inside" height=40
      row position="absolute" bottom=0 height=40 -exact-scroll-content-inset="bottom #books 8px"
      row position="absolute" bottom=0 height=40 -exact-scroll-content-inset="bottom #detail 8px"
"##,
    );
    let mut engine = CoreEngine::new(&plan, 1, host(sample_at(402., 874.).viewport())).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    let books = node_id(&mut engine, "books");
    let inner = node_id(&mut engine, "inner");
    let inside = node_id(&mut engine, "inside");
    let node = node_id(&mut engine, "toggle");
    for step in 0..3 {
        if step > 0 {
            engine.post(exact_engine_api::Event::Press { node });
            assert_eq!(engine.run(), Verdict::Accepted);
            sync_snapshot(&mut engine, &mut scene);
        }
        assert!(scene.row::<ScrollPolicy>(inside).is_none());
        assert!(scene.row::<ScrollPolicy>(inner).is_none());
        let edges = scene
            .row::<ScrollPolicy>(books)
            .map(|(p, _)| (p.content_bottom, p.vertical_bottom));
        assert_eq!(edges, (step != 1).then_some((48., 40.)));
    }
}

#[test]
fn a_bar_reserves_in_a_native_view_and_releases_it_for_a_scroll() {
    let plan = compile(
        r##"
component App:
  state step = 0
  action next:
    step = step + 1
  view:
    column position="relative" height=330:
      button "Next" press=next testId="next"
      row flex=1:
        if step == 3:
          scroll id="results" testId="scroll" flex=1
        else:
          results-table id=(step == 2 ? "other" : "results") testId="table" flex=1
      row navigationKey="2" position="absolute" bottom=0 height=96 -exact-scroll-content-inset="bottom #other"
      row position="absolute" bottom=0 height=(step == 1 ? 72 : 40) -exact-scroll-content-inset="bottom #results 8px"
"##,
    );
    let mut engine = CoreEngine::new(&plan, 1, host(sample_at(402., 874.).viewport())).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    let node = node_id(&mut engine, "next");
    for (step, port, edges) in [
        (0, "table", Some((48., 40.))),
        (1, "table", Some((80., 72.))),
        (2, "table", None),
        (3, "scroll", Some((48., 40.))),
        (4, "table", Some((48., 40.))),
    ] {
        if step > 0 {
            engine.post(exact_engine_api::Event::Press { node });
            assert_eq!(engine.run(), Verdict::Accepted);
            sync_snapshot(&mut engine, &mut scene);
        }
        let port = node_id(&mut engine, port);
        let row = scene.row::<ScrollPolicy>(port);
        let found = row.map(|(p, _)| (p.content_bottom, p.vertical_bottom));
        assert_eq!(found, edges, "step {step}");
    }
}
