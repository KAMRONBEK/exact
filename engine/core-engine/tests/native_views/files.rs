use super::*;
use exact_engine_api::ShownInputs;

/// The open picker holds the count, so files chosen before the input turned single arrive whole.
#[test]
fn files_picked_before_an_input_turns_single_all_arrive() {
    let plan = contract::compile(
        r#"component App:
  state many = true
  state log = ""
  action preview(files: Picked[]):
    many = false
    log = files.length.toString()
  action picked(files: Picked[]):
    log = log + " " + files.length.toString()
  view:
    column:
      input type="file" multiple=many input=preview change=picked aria-label="Import" testId="files"
      text log testId="log"
"#,
    )
    .unwrap();
    let mut engine = CoreEngine::new(
        plan,
        1,
        HostInputs {
            viewport: exact_engine_api::DEFAULT_VIEWPORT,
            platform: Box::new(FixedMeasure),
            column: StyleColumn::Ios,
        },
    )
    .unwrap();
    let identity = engine.shown_identity();
    let mut scene = Snapshot::default();
    engine.open("/").unwrap();
    apply_next(&mut engine, &mut scene);
    let mut find = |name: &str| {
        let Ok(Answered::Node(Some(id))) = engine.sync(Question::Find {
            test_id: name.into(),
        }) else {
            panic!("missing {name}")
        };
        id
    };
    let (file, log) = (find("files"), find("log"));
    let generation = scene.item(file).unwrap().node.generation;
    let multiple = |scene: &Snapshot| {
        let row = scene.row::<exact_scene::FormControl>(file);
        row.is_some_and(|row| row.0.flags & 32 != 0)
    };
    assert!(multiple(&scene));
    let one = "app:/tmp/picked/a/0\0one.png\0image/png\015";
    let wire = [one, one].join("\0");
    for (kind, expected) in [
        (NativeEvent::ControlInput, "2"),
        (NativeEvent::ControlChange, "2 2"),
    ] {
        let target = Target::new(scene.header.revision, file, generation);
        let event = Event::Native {
            target,
            kind,
            value: wire.clone(),
            request: 0,
        };
        let queued = engine.post_shown(identity, target.revision, generation, event);
        assert_eq!(queued, Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted, "{kind:?}");
        apply_next(&mut engine, &mut scene);
        assert!(!multiple(&scene));
        assert_eq!(scene.row::<exact_scene::Text>(log).unwrap().1, expected);
    }
}
