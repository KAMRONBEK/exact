use super::*;
use exact_engine_api::{Event, ScrollMotion};

const DIARY: &str = include_str!("diary.contract");

fn open(source: &str) -> (CoreEngine, Snapshot) {
    let mut engine = uikit(&compile(source), host(sample_at(390., 800.).viewport()));
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    (engine, scene)
}

fn send(engine: &mut CoreEngine, scene: &mut Snapshot, event: Event) {
    assert_eq!(engine.post(event), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    sync_snapshot(engine, scene);
}

fn extent(engine: &mut CoreEngine, scene: &Snapshot) -> f32 {
    let list = node_id(engine, "days");
    scene
        .row::<exact_scene::ScrollExtent>(list)
        .unwrap()
        .0
        .height
}

fn frame(engine: &mut CoreEngine, scene: &Snapshot, name: &str) -> (f32, f32, f32, f32) {
    let list = node_id(engine, "days");
    let mut id = node_id(engine, name);
    let node = scene.item(id).unwrap().node;
    let (mut x, mut y) = (0., 0.);
    // A window slot can introduce another parent between the section and list.
    while id != list {
        let part = scene.item(id).unwrap().node;
        x += part.x;
        y += part.y;
        id = scene.parent(id).unwrap();
    }
    (x, y, node.width, node.height)
}

#[test]
fn grouped_window_keeps_the_same_card_edges_and_row_positions_as_the_full_list() {
    for style in ["inset-grouped", "grouped", "plain"] {
        let source = DIARY.replace("inset-grouped", style);
        let (mut whole, all) = open(&source.replace(" virtualized=true", ""));
        let (mut engine, mut scene) = open(&source);
        let end = extent(&mut whole, &all) - 600.;
        let mut offset = 0.;
        loop {
            let mut count = 0;
            for s in 0..8 {
                let section = format!("section-{s}");
                let expected = frame(&mut whole, &all, &section);
                let test_id = section.clone();
                if let Answered::Node(None) = engine.sync(Question::Find { test_id }).unwrap() {
                    let (_, y, _, height) = expected;
                    assert!(
                        y >= offset + 600. || y + height <= offset,
                        "missing {style} {section} at {offset}"
                    );
                    continue;
                }
                count += 1;
                let actual = frame(&mut engine, &scene, &section);
                assert_eq!(actual, expected, "{style} {offset} {section}");
                for r in [0, 11] {
                    let row = format!("row-{s}-{r}");
                    assert_eq!(
                        frame(&mut engine, &scene, &row),
                        frame(&mut whole, &all, &row)
                    );
                    assert_eq!(
                        node_text(&mut engine, &scene, &format!("title-{s}-{r}")),
                        format!("Day 0 item {s}.{r}")
                    );
                }
            }
            assert!((1..8).contains(&count), "{style} {offset} {count}");
            if offset == end {
                break;
            }
            offset = (offset + 400.).min(end);
            let node = node_id(&mut engine, "days");
            send(
                &mut engine,
                &mut scene,
                Event::Scroll {
                    node,
                    motion: ScrollMotion::Offset(offset.into()),
                    position: None,
                },
            );
        }
        assert_eq!(extent(&mut engine, &scene), end + 600., "{style}");
        let node = node_id(&mut engine, "next");
        send(&mut engine, &mut scene, Event::Press { node });
        assert_eq!(
            node_text(&mut engine, &scene, "title-0-0"),
            "Day 1 item 0.0"
        );
        assert!(matches!(
            engine.sync(Question::Find {
                test_id: "title-7-11".into()
            }),
            Ok(Answered::Node(None))
        ));
    }
}

#[test]
fn a_row_key_belongs_to_its_section_when_items_move() {
    let (mut engine, mut scene) = open(
        r#"
component App:
  state items = ["a", "b"]
  action swap:
    items = ["b", "a"]
  view:
    column:
      button "Swap" testId="swap" press=swap
      list listStyle="grouped" virtualized=true estimated-item-height=180 height=500:
        for s in range(40) key=s:
          section:
            header:
              text `Group ${s}`
            for item in items key=item:
              row testId=`${s}-${item}`:
                text item
            footer:
              text "Two items"
"#,
    );
    let ids = |engine: &mut CoreEngine| ["0-a", "1-a"].map(|id| node_id(engine, id));
    let before = ids(&mut engine);
    assert_ne!(before[0], before[1]);
    let node = node_id(&mut engine, "swap");
    send(&mut engine, &mut scene, Event::Press { node });
    assert_eq!(ids(&mut engine), before);
    for s in 0..2 {
        let y =
            |engine: &mut CoreEngine, item| node_frame(engine, &scene, &format!("{s}-{item}")).1;
        assert!(y(&mut engine, "b") < y(&mut engine, "a"));
    }
}

#[test]
fn section_margins_collapse_across_slots_and_follow_the_first_key() {
    for column in [Column::Ios, Column::Mac, Column::Web] {
        for (style, attrs, labels) in [
            ("grouped", "", false),
            ("grouped", "", true),
            ("plain", "margin-top=36 margin-bottom=12", false),
            (
                "grouped",
                "margin-top=\"40px\" margin-bottom=\"10px\"",
                false,
            ),
            ("inset-grouped", "margin-top=0", false),
            ("inset-grouped", "margin-top=8 margin-bottom=22", false),
        ] {
            let positions = |window: &str| {
                let (head, tail) = if labels {
                    (
                        "header:\n              text \"Heading\"",
                        "footer:\n              text \"Footer\"",
                    )
                } else {
                    ("", "")
                };
                let source = format!(
                    r#"component App:
  state groups = [0, 1, 2]
  action swap:
    groups = [1, 0, 2]
  view:
    column width="100%" height="100%":
      button "Swap" testId="swap" press=swap
      list listStyle="{style}" height=600 {window} testId="days":
        for i in groups key=i:
          section {attrs} testId=`s${{i}}`:
            {head}
            row min-height=250:
              text "A"
            {tail}
"#
                );
                let mut inputs = host(sample_at(390., 800.).viewport());
                inputs.column = column;
                let mut engine = CoreEngine::selected(
                    &compile(&source),
                    1,
                    inputs,
                    // Products resolve platform metrics separately from literal styles.
                    exact_core_link::DYNAMIC.in_column(column),
                )
                .unwrap();
                engine.open("/").unwrap();
                let mut scene = Snapshot::default();
                sync_snapshot(&mut engine, &mut scene);
                let read = |engine: &mut CoreEngine, scene: &Snapshot| {
                    (
                        frame(engine, scene, "s0"),
                        frame(engine, scene, "s1"),
                        extent(engine, scene),
                    )
                };
                let before = read(&mut engine, &scene);
                let node = node_id(&mut engine, "swap");
                send(&mut engine, &mut scene, Event::Press { node });
                (before, read(&mut engine, &scene))
            };
            let eager = positions("");
            let window = positions("virtualized=true estimated-item-height=220");
            assert_eq!(window, eager, "{column:?} {style} {attrs} labels {labels}");
        }
    }
}

#[test]
fn the_controller_can_remove_the_opening_gap_through_a_window_slot() {
    let plan = compile(
        r#"routes nav:
  home "/"
component App:
  view:
    main viewport-fit="cover" width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` position="absolute" inset=0 testId="owner":
          list listStyle="inset-grouped" height=400 testId="days" virtualized=true:
            for i in range(20) key=i:
              section testId=`s${i}`:
                row min-height=52:
                  text "Mount Fuji"
"#,
    );
    let mut engine = CoreEngine::new(&plan, 1, host(sample_at(466., 678.).viewport())).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    let owner = mounted(&mut engine, &scene, "owner");
    let report = OwnerSample {
        width: 466.,
        height: 678.,
        cover: 1,
        ..Default::default()
    };
    let margins = exact_engine_api::ControllerMargins {
        left: 20.,
        right: 0.,
        first_section_top: 0.,
    };
    let verdict = engine.update_controller_native(
        owner,
        report,
        None,
        margins,
        Default::default(),
        Default::default(),
    );
    assert!(matches!(verdict, Verdict::Accepted | Verdict::Idle));
    sync_snapshot(&mut engine, &mut scene);
    assert_eq!(frame(&mut engine, &scene, "s0").1, 0.);
}
