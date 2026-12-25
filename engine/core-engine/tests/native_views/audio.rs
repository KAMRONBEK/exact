use super::*;
use exact_core_engine::HostCommand;

#[test]
fn a_player_reports_to_the_handler_of_the_source_that_it_loaded() {
    use exact_engine_api::{ShownInput, ShownInputs};

    let plan = compile_app(
        r#"{"name":"Player","app":{"id":"org.example.player","name":"Player"}}"#,
        r#"component App:
  state log = ""
  state chapter = "one.mp3"
  state busy = false
  action ran:
    log = `${log} play`
  action halted:
    log = `${log} pause`
  action finished:
    log = `${log} ended`
  action failed(message: string):
    log = `${log} ${message}`
  action tick(t: number):
    log = `${log} at ${t}`
  action length(d: number):
    log = `${log} of ${d}`
  action next:
    chapter = "two.mp3"
  action back:
    fastSeek("player", 30.5)
    fastSeek("player", 60)
    fastSeek("player", 0 / 0)
  action cover:
    busy = true
  view:
    column:
      column inert=busy:
        audio chapter id="player" testId="player" play=ran pause=halted ended=finished error=failed timeupdate=tick durationchange=length
      video "assets/clip.mp4" testId="clip"
      video "assets/film.mp4" testId="film" pause=halted error=failed timeupdate=tick
      button "Next" press=next testId="next"
      button "Cover" press=cover testId="cover"
      button "Back" press=back testId="back"
      text log testId="log"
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
        column: StyleColumn::Ios,
    };
    let mut links = exact_core_link::dynamic(StyleColumn::Ios);
    links.native = Some(&exact_core_plan::native_tables::NativeTables::UIKIT_TEST);
    let mut engine = CoreEngine::product(plan, 1, host, links).unwrap();
    let mut snapshot = Snapshot::default();
    engine.open("/").unwrap();
    apply_next(&mut engine, &mut snapshot);
    let find = |engine: &mut CoreEngine, id: &str| match engine
        .sync(Question::Find { test_id: id.into() })
    {
        Ok(Answered::Node(Some(node))) => node,
        other => panic!("missing {id}: {other:?}"),
    };
    let [player, clip, film, next, cover, back, log] =
        ["player", "clip", "film", "next", "cover", "back", "log"].map(|id| find(&mut engine, id));
    let time =
        |engine: &mut CoreEngine, snapshot: &Snapshot, node, kind, seconds: f64, source: &str| {
            let generation = snapshot.item(node).unwrap().node.generation;
            let target = Target::new(snapshot.header.revision, node, generation);
            let shown = engine.shown_identity();
            let posted = engine.post_shown(
                shown,
                target.revision,
                target.generation,
                ShownInput::from(Event::Native {
                    target,
                    kind,
                    request: seconds.to_bits(),
                    value: source.into(),
                }),
            );
            assert_eq!(posted, Verdict::Queued);
        };
    let report = |engine: &mut CoreEngine, snapshot: &Snapshot, node, kind, source: &str| {
        time(engine, snapshot, node, kind, 0., source)
    };
    let text = |snapshot: &Snapshot| snapshot.row::<exact_scene::Text>(log).unwrap().1.to_owned();

    use NativeEvent::{DurationChange, Ended, MediaError, Pause, Play, TimeUpdate};
    for kind in [Play, Pause, Ended, MediaError] {
        report(&mut engine, &snapshot, player, kind, "one.mp3");
        assert_eq!(engine.run(), Verdict::Accepted);
        report(&mut engine, &snapshot, clip, kind, "assets/clip.mp4");
        assert_eq!(engine.run(), Verdict::Dropped);
    }
    apply_next(&mut engine, &mut snapshot);
    assert_eq!(text(&snapshot), " play pause ended error");

    time(
        &mut engine,
        &snapshot,
        player,
        DurationChange,
        120.25,
        "one.mp3",
    );
    time(&mut engine, &snapshot, player, TimeUpdate, 60.5, "one.mp3");
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(engine.run(), Verdict::Accepted);
    for seconds in [f64::NAN, f64::INFINITY, -1.] {
        time(
            &mut engine,
            &snapshot,
            player,
            TimeUpdate,
            seconds,
            "one.mp3",
        );
        assert_eq!(engine.run(), Verdict::AppRefused);
    }
    apply_next(&mut engine, &mut snapshot);
    assert_eq!(text(&snapshot), " play pause ended error of 120.25 at 60.5");

    assert_eq!(engine.post(Event::Press { node: back }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    apply_next(&mut engine, &mut snapshot);
    let commands = engine.take_host_commands();
    let seek = |second: f64| HostCommand::SeekMedia(player, second.to_bits());
    assert_eq!(commands, [seek(30.5), seek(60.)]);

    // The press is ahead of the reports in the queue.
    assert_eq!(engine.post(Event::Press { node: next }), Verdict::Queued);
    report(&mut engine, &snapshot, player, Pause, "one.mp3");
    time(&mut engine, &snapshot, player, TimeUpdate, 61., "one.mp3");
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(engine.run(), Verdict::Dropped);
    assert_eq!(engine.run(), Verdict::Dropped);
    apply_next(&mut engine, &mut snapshot);
    assert_eq!(text(&snapshot), " play pause ended error of 120.25 at 60.5");

    assert_eq!(engine.post(Event::Press { node: cover }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    apply_next(&mut engine, &mut snapshot);
    assert!(snapshot.inert(player));
    report(&mut engine, &snapshot, player, Pause, "two.mp3");
    assert_eq!(engine.run(), Verdict::Accepted);
    apply_next(&mut engine, &mut snapshot);
    assert_eq!(
        text(&snapshot),
        " play pause ended error of 120.25 at 60.5 pause"
    );

    let film_time = |engine: &mut CoreEngine, snapshot: &Snapshot, source: &str| {
        time(engine, snapshot, film, TimeUpdate, 4.5, source);
        engine.run()
    };
    assert_eq!(
        film_time(&mut engine, &snapshot, "one.mp3"),
        Verdict::Dropped
    );
    assert_eq!(
        film_time(&mut engine, &snapshot, "assets/film.mp4"),
        Verdict::Accepted
    );
    apply_next(&mut engine, &mut snapshot);
    assert!(text(&snapshot).ends_with(" pause at 4.5"));
}
