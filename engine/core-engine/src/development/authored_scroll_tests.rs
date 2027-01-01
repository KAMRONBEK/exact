use super::*;
use exact_engine_api::ScrollMotion;

/// A horizontal strip of two pages and a vertical port of two blocks, each with a bound
/// offset. A press remounts the strip, which reports its scrolls to `moved`.
const APP: &str = r#"component App:
  state x = 200
  state y = 80
  state note = 0
  state shown = true
  state last = 999
  action moved(left: number, top: number):
    last = left
  action bump:
    note = note + 1
  action near:
    x = 40
  action past:
    x = 900
  action before:
    x = 0 - 50
  action lower:
    y = 30
  action toggle:
    shown = !shown
  view:
    column:
      if shown:
        scroll width=200 height=60 overflow-x="auto" overflow-y="hidden" scrollLeft=x scroll=moved testId="across":
          row:
            column width=200 height=50 flex-shrink=0
            column width=200 height=50 flex-shrink=0
      scroll width=200 height=60 scrollTop=y testId="down":
        column height=100 flex-shrink=0
        column height=100 flex-shrink=0
      text `${note}` testId="note"
      button "Bump" press=bump testId="bump"
      button "Near" press=near testId="near"
      button "Past" press=past testId="past"
      button "Before" press=before testId="before"
      button "Lower" press=lower testId="lower"
      button "Toggle" press=toggle testId="toggle"
"#;

fn open(source: &str, authored: bool) -> (tempfile::TempDir, CoreEngine) {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    std::fs::write(&entry, source).unwrap();
    let app = Compiled::new(&entry).unwrap();
    let mut engine = match authored {
        true => CoreEngine::compiled_for_test(&app, 1, false).unwrap(),
        false => CoreEngine::compiled(&app, 1).unwrap(),
    };
    engine.open("/").unwrap();
    (dir, engine)
}

fn node(engine: &mut CoreEngine, test_id: &str) -> u32 {
    let found = engine.sync(Question::Find {
        test_id: test_id.into(),
    });
    let Ok(Answered::Node(Some(node))) = found else {
        panic!("no node has test ID {test_id:?}");
    };
    node
}

fn run(engine: &mut CoreEngine, event: Event) {
    assert_eq!(engine.post(event), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
}

fn press(engine: &mut CoreEngine, test_id: &str) {
    let node = node(engine, test_id);
    run(engine, Event::Press { node });
}

/// Scroll a port and return the furthest offset the engine reports for it.
fn scroll(engine: &mut CoreEngine, test_id: &str, motion: ScrollMotion) -> f64 {
    let node = node(engine, test_id);
    run(
        engine,
        Event::Scroll {
            node,
            motion,
            position: None,
        },
    );
    let Cause::Event(Event::Scroll {
        position: Some(position),
        ..
    }) = engine.turns(0).last().unwrap().cause
    else {
        panic!("the scroll turn records no position");
    };
    position.maximum
}

fn travelled(engine: &mut CoreEngine, test_id: &str) -> [f64; 2] {
    let node = node(engine, test_id);
    let offsets = engine.scroll_offsets();
    offsets
        .iter()
        .find(|s| s.0 == node)
        .map_or([0.; 2], |s| s.1)
}

#[test]
fn an_authored_test_engine_opens_each_scroller_at_its_request() {
    let (_dir, mut engine) = open(APP, true);
    assert_eq!(travelled(&mut engine, "across"), [200., 0.]);
    assert_eq!(travelled(&mut engine, "down"), [0., 80.]);
    // Opening at a request reports no scroll.
    assert_eq!(engine.state(&["last".into()]).unwrap(), ["999"]);
}

#[test]
fn a_scroll_away_stays_until_the_request_changes() {
    let (_dir, mut engine) = open(APP, true);
    let maximum = scroll(&mut engine, "across", ScrollMotion::By(-150.));
    assert_eq!(travelled(&mut engine, "across"), [50., 0.]);
    // The scroll started from the request, and `moved` hears where it ended.
    assert_eq!(engine.state(&["last".into()]).unwrap(), ["50"]);
    // An unrelated write renders the same request again.
    press(&mut engine, "bump");
    assert_eq!(travelled(&mut engine, "across"), [50., 0.]);
    // The other port's request changes, and only that port moves.
    press(&mut engine, "lower");
    assert_eq!(travelled(&mut engine, "across"), [50., 0.]);
    assert_eq!(travelled(&mut engine, "down"), [0., 30.]);
    press(&mut engine, "near");
    assert_eq!(travelled(&mut engine, "across"), [40., 0.]);
    // A request past either end stops at that end.
    press(&mut engine, "past");
    assert_eq!(travelled(&mut engine, "across"), [maximum, 0.]);
    assert!(maximum > 40. && maximum < 900., "{maximum}");
    press(&mut engine, "before");
    assert_eq!(travelled(&mut engine, "across"), [0., 0.]);
}

#[test]
fn a_remounted_scroller_takes_its_request_again() {
    let (_dir, mut engine) = open(APP, true);
    scroll(&mut engine, "across", ScrollMotion::Start);
    assert_eq!(travelled(&mut engine, "across"), [0., 0.]);
    press(&mut engine, "toggle");
    press(&mut engine, "toggle");
    assert_eq!(travelled(&mut engine, "across"), [200., 0.]);
}

#[test]
fn an_engine_a_host_may_present_leaves_each_request_to_the_host() {
    let (_dir, mut engine) = open(APP, false);
    assert!(engine.scroll_offsets().is_empty());
    scroll(&mut engine, "across", ScrollMotion::By(30.));
    press(&mut engine, "near");
    assert_eq!(travelled(&mut engine, "across"), [30., 0.]);
}

#[test]
fn a_sideways_scroll_opens_at_its_trailing_edge_and_then_leaves_the_reader_alone() {
    let source = APP
        .replace("scrollLeft=x", r#"scroll-start="end""#)
        .replace("x = 40", "x = 41");
    let (_dir, mut engine) = open(&source, true);
    assert_eq!(travelled(&mut engine, "across"), [200., 0.]);
    assert_eq!(engine.state(&["last".into()]).unwrap(), ["999"]);
    scroll(&mut engine, "across", ScrollMotion::By(-150.));
    press(&mut engine, "bump");
    assert_eq!(travelled(&mut engine, "across"), [50., 0.]);
    press(&mut engine, "toggle");
    press(&mut engine, "toggle");
    assert_eq!(travelled(&mut engine, "across"), [200., 0.]);
}

const MESSAGES: &str = r#"component App:
  state count = 100
  action append:
    count = count + 1
  action jump:
    scrollIntoView("messages", count - 1, block="end", behavior="instant")
  view:
    column:
      list id="messages" testId="port" virtualized=true listStyle="none" height=120 scroll-start="end" scrollFollowEnd=true:
        for i in range(count) key=i:
          view height=80 testId=`line-${i}`
      button "Append" press=append testId="append"
      button "Jump" press=jump testId="jump"
"#;

#[test]
fn an_append_preserves_the_initial_page_while_reading_older_messages() {
    let source = MESSAGES.replace("count = 100", "count = 4");
    let (_dir, mut engine) = open(&source, true);
    scroll(&mut engine, "port", ScrollMotion::Start);
    press(&mut engine, "append");
    assert_eq!(travelled(&mut engine, "port"), [0.; 2]);
    node(&mut engine, "line-4");
    press(&mut engine, "jump");
    assert_eq!(travelled(&mut engine, "port"), [0., 280.]);
}

#[test]
fn only_an_authored_window_places_and_follows_its_measured_end() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    std::fs::write(&entry, MESSAGES).unwrap();
    let app = Compiled::new(&entry).unwrap();
    let mut presented = CoreEngine::compiled(&app, 1).unwrap();
    presented.open("/").unwrap();
    assert_eq!(travelled(&mut presented, "port"), [0.; 2]);
    let mut engine = CoreEngine::compiled_for_test(&app, 2, false).unwrap();
    engine.open("/").unwrap();
    let port = node(&mut engine, "port");
    let at_end = |engine: &mut CoreEngine, last: &str| {
        let position = engine.probe_window_position(port).unwrap();
        assert!(position.maximum > 0.);
        assert_eq!(position.offset, position.maximum);
        let mut scene = exact_scene::Producer::new(1, 1).unwrap();
        scene.walked(engine.walk().unwrap().unwrap()).unwrap();
        let bottom = |id| {
            let (_, y, _, h) = scene.snapshot().window_frame(id).unwrap();
            f64::from(y + h)
        };
        assert_eq!(bottom(node(engine, last)) - bottom(port), position.offset);
        assert!(matches!(
            engine.sync(Question::Find {
                test_id: "line-0".into()
            }),
            Ok(Answered::Node(None))
        ));
    };
    at_end(&mut engine, "line-99");
    press(&mut engine, "append");
    at_end(&mut engine, "line-100");
    scroll(&mut engine, "port", ScrollMotion::Start);
    press(&mut engine, "append");
    assert_eq!(travelled(&mut engine, "port"), [0.; 2]);
    press(&mut engine, "jump");
    at_end(&mut engine, "line-101");
}

/// A port bound to `x`, which two timers change 100 ms apart.
const TIMED: &str = r#"component App:
  state x = 200
  action near:
    x = 40
  action back:
    x = 200
  task first mount:
    after(100, near)
  task second mount:
    after(200, back)
  view:
    scroll width=200 height=60 overflow-x="auto" overflow-y="hidden" scrollLeft=x testId="across":
      row:
        column width=400 height=50 flex-shrink=0
"#;

#[test]
fn a_clock_step_applies_each_timers_request_as_its_turn_ends() {
    let (_dir, mut engine) = open(TIMED, true);
    scroll(&mut engine, "across", ScrollMotion::By(-150.));
    assert_eq!(travelled(&mut engine, "across"), [50., 0.]);
    // One step fires both timers, each in a turn of its own. The first request moves the
    // port, so the second, which repeats the opening request, moves it back.
    let first = engine.next_turn_index();
    engine.forget_turns(first);
    run(&mut engine, Event::Clock { by_ms: Some(300.) });
    let turns = engine.turns(first);
    assert!(turns.len() >= 2);
    for (turn, (handler, old, line)) in turns.iter().zip([("near", "200", 4), ("back", "40", 6)]) {
        let detail = engine.detail(turn.index).unwrap();
        assert_eq!(detail.handler.as_deref(), Some(handler));
        assert_eq!(detail.old[0].as_deref(), Some(old));
        let source = turn.writes[0].source.unwrap();
        assert_eq!(engine.source_place(source).unwrap().line, line);
    }
    assert_eq!(travelled(&mut engine, "across"), [200., 0.]);
}

#[test]
fn a_replayed_deadline_applies_its_request_as_its_turn_ends() {
    let (_dir, mut engine) = open(TIMED, true);
    scroll(&mut engine, "across", ScrollMotion::By(-150.));
    let arm = engine.armed_deadline().unwrap();
    assert_eq!(engine.post_deadline(arm, 100.), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(travelled(&mut engine, "across"), [40., 0.]);
    let fired = engine
        .turns(0)
        .into_iter()
        .filter_map(|turn| match turn.cause {
            Cause::ClockFired(firing) => Some(*firing),
            _ => None,
        });
    let (_dir, mut replayed) = open(TIMED, true);
    scroll(&mut replayed, "across", ScrollMotion::By(-150.));
    for firing in fired {
        assert_eq!(replayed.replay_clock_step(&firing), Verdict::Accepted);
    }
    assert_eq!(travelled(&mut replayed, "across"), [40., 0.]);
}

/// A strip whose first timer changes its request and whose second reads the last page's
/// frame, 100 ms later.
const FRAMED: &str = r#"component App:
  state x = 200
  state seen = 999
  action near:
    x = 40
  action read:
    let last = frame("last")
    seen = last.x
  task first mount:
    after(100, near)
  task second mount:
    after(200, read)
  view:
    column:
      scroll width=200 height=60 overflow-x="auto" overflow-y="hidden" scrollLeft=x testId="across":
        row:
          column width=200 height=50 flex-shrink=0
          column id="last" width=200 height=50 flex-shrink=0
"#;

#[test]
fn a_later_turn_of_a_clock_step_reads_frames_at_the_moved_offset() {
    // One step fires both timers: the second reads the page where the first left it.
    let (_dir, mut stepped) = open(FRAMED, true);
    run(&mut stepped, Event::Clock { by_ms: Some(300.) });
    assert_eq!(travelled(&mut stepped, "across"), [40., 0.]);
    assert_eq!(stepped.state(&["seen".into()]).unwrap(), ["160"]);
    // One deadline wake does the same, and each of its steps replays to the same read.
    let (_dir, mut woken) = open(FRAMED, true);
    let arm = woken.armed_deadline().unwrap();
    assert_eq!(woken.post_deadline(arm, 300.), Verdict::Queued);
    assert_eq!(woken.run(), Verdict::Accepted);
    assert_eq!(woken.state(&["seen".into()]).unwrap(), ["160"]);
    let (_dir, mut replayed) = open(FRAMED, true);
    for turn in woken.turns(0) {
        if let Cause::ClockFired(firing) = turn.cause {
            assert_eq!(replayed.replay_clock_step(&firing), Verdict::Accepted);
        }
    }
    assert_eq!(replayed.state(&["seen".into()]).unwrap(), ["160"]);
    assert_eq!(replayed.turns(0), woken.turns(0));
}

/// A port that is not displayed and one inside a box that is not, each with a request.
const HIDDEN: &str = r#"component App:
  state shown = false
  action toggle:
    shown = !shown
  view:
    column:
      scroll width=200 height=60 display=(shown ? "flex" : "none") overflow-x="auto" overflow-y="hidden" scrollLeft=200 testId="own":
        row:
          column width=400 height=50 flex-shrink=0
      column display=(shown ? "flex" : "none"):
        scroll width=200 height=60 overflow-x="auto" overflow-y="hidden" scrollLeft=200 testId="inner":
          row:
            column width=400 height=50 flex-shrink=0
      button "Toggle" press=toggle testId="toggle"
"#;

#[test]
fn a_scroller_that_is_not_displayed_takes_its_request_once_it_is() {
    let (_dir, mut engine) = open(HIDDEN, true);
    assert!(engine.scroll_offsets().is_empty());
    press(&mut engine, "toggle");
    assert_eq!(travelled(&mut engine, "own"), [200., 0.]);
    assert_eq!(travelled(&mut engine, "inner"), [200., 0.]);
    // Hidden again, a port keeps its offset and the request already applied to it.
    scroll(&mut engine, "own", ScrollMotion::By(-150.));
    press(&mut engine, "toggle");
    press(&mut engine, "toggle");
    assert_eq!(travelled(&mut engine, "own"), [50., 0.]);
    assert_eq!(travelled(&mut engine, "inner"), [200., 0.]);
}

/// A port whose content a press narrows.
const SIZED: &str = r#"component App:
  state wide = 400
  action shrink:
    wide = 250
  action fit:
    wide = 100
  view:
    column:
      scroll width=200 height=60 overflow-x="auto" overflow-y="hidden" scrollLeft=200 testId="across":
        row:
          column width=wide height=50 flex-shrink=0
      button "Shrink" press=shrink testId="shrink"
      button "Fit" press=fit testId="fit"
"#;

#[test]
fn an_offset_follows_its_range_when_the_content_shrinks() {
    let (_dir, mut engine) = open(SIZED, true);
    assert_eq!(travelled(&mut engine, "across"), [200., 0.]);
    press(&mut engine, "shrink");
    assert_eq!(travelled(&mut engine, "across"), [50., 0.]);
    press(&mut engine, "fit");
    assert_eq!(travelled(&mut engine, "across"), [0., 0.]);
}

#[test]
fn a_reveal_uses_the_id_mounted_by_the_action_and_reports_only_movement() {
    let source = r#"component App:
  state shown = false
  state y = 0
  state ends = 0
  action moved(left: number, top: number):
    y = top
  action stop:
    ends = ends + 1
  action show:
    shown = true
    scrollIntoView("end", block="end", behavior="instant")
  view:
    column:
      button "Jump" press=show testId="show"
      list listStyle="none" height=120 testId="chat" scroll=moved scrollend=stop:
        column height=480 flex-shrink=0 testId="end"
        if shown:
          column id="end" height=1
"#;
    let (_dir, mut engine) = open(source, true);
    press(&mut engine, "show");
    assert_eq!(travelled(&mut engine, "chat"), [0., 361.]);
    let turn = engine.turns(0).pop().unwrap();
    assert!(turn
        .writes
        .iter()
        .any(|w| w.slot == "y" && w.value == "361"));
    press(&mut engine, "show");
    assert_eq!(
        engine.state(&["y".into(), "ends".into()]).unwrap(),
        ["361", "1"]
    );
}

#[test]
fn a_nested_reveal_moves_the_inner_clip_before_aligning_the_outer_one() {
    let source = include_str!("../../tests/fixtures/nested-reveal.contract");
    let (_dir, mut engine) = open(source, true);
    for action in ["jump", "nearest"] {
        press(&mut engine, action);
        assert_eq!(travelled(&mut engine, "across"), [95., 0.]);
        assert_eq!(travelled(&mut engine, "inner"), [0., 160.]);
        assert_eq!(travelled(&mut engine, "outer"), [0., 220.]);
    }
}

#[test]
fn orientation_resolves_after_resize_handlers_settle() {
    let source = r#"component App:
  state mode = "portrait"
  action sized(width: number, height: number):
    mode = (width > height ? "landscape" : "portrait")
  view:
    column width="100%" height=100 resize=sized orientationlock=mode
"#;
    let (_dir, mut engine) = open(source, true);
    let lock = engine.orientationlock();
    assert_eq!(lock.mask, 12);
    assert_eq!(lock.revision, 1);
    let narrow = Viewport {
        width: 80.,
        ..DEFAULT_VIEWPORT
    };
    assert_eq!(engine.resize(narrow), Verdict::Accepted);
    assert_eq!(engine.orientationlock().mask, 3);
    let wide = exact_engine_api::ViewportSample::default();
    assert_eq!(engine.resize_with_sample(wide), Verdict::Accepted);
    assert_eq!(engine.orientationlock().mask, 12);
}

#[test]
fn truncation_settles_before_the_next_press_in_an_authored_test() {
    let source = r#"component App:
  state long = false
  state reports = ""
  action record(truncated: bool):
    reports = `${reports}${truncated},`
  action toggle:
    long = !long
  view:
    column:
      p (long ? "one two three four five six seven eight nine ten" : "one") width=80 height=40 flex-shrink=0 overflow="hidden" font-size=16 line-clamp=2 truncationchange=record
      button "Toggle" press=toggle testId="toggle"
"#;
    let (_dir, mut engine) = open(source, true);
    let reports = ["reports".into()];
    assert_eq!(engine.state(&reports).unwrap(), [r#""false,""#]);
    press(&mut engine, "toggle");
    assert_eq!(engine.state(&reports).unwrap(), [r#""false,true,""#]);
    press(&mut engine, "toggle");
    assert_eq!(engine.state(&reports).unwrap(), [r#""false,true,false,""#]);
}

#[test]
fn a_resize_reports_the_content_box_once_per_size_and_mount() {
    let source = r#"component App:
  state shown = true
  state reports = 0
  state w = 0
  state h = 0
  state edge = 0
  action sized(width: number, height: number, box: DOMRectReadOnly):
    reports = reports + 1
    w = width
    h = height
    edge = box.right
  action toggle:
    shown = !shown
  view:
    column:
      button "Toggle" press=toggle testId="toggle"
      if shown:
        column width="100%" height=90 box-sizing="border-box" padding=8 border-style="solid" border-width=2 border-color="black" resize=sized
"#;
    let (_dir, mut engine) = open(source, true);
    assert_eq!(engine.state(&["reports".into()]).unwrap(), ["1"]);
    let viewport = Viewport {
        width: 320.,
        height: 500.,
        ..DEFAULT_VIEWPORT
    };
    assert_eq!(engine.resize(viewport), Verdict::Accepted);
    assert_eq!(engine.resize(viewport), Verdict::Accepted);
    press(&mut engine, "toggle");
    press(&mut engine, "toggle");
    let paths = ["w", "h", "edge", "reports"].map(str::to_owned);
    assert_eq!(engine.state(&paths).unwrap(), ["300", "70", "308", "3"]);
}

#[test]
fn resize_and_reveal_settle_before_the_next_firing_in_the_same_clock_step() {
    let source = r#"component App:
  state tall = false
  state h = 0
  state seen = 0
  action sized(width: number, height: number):
    h = height
    scrollIntoView("end", block="end")
  action grow:
    tall = true
  action read:
    let last = frame("end")
    seen = h + last.y
  task first mount:
    after(100, grow)
  task second mount:
    after(200, read)
  view:
    scroll width=200 height=120 testId="port":
      column resize=sized width=200 height=(tall ? 480 : 50) flex-shrink=0
      column id="end" height=1
"#;
    let (_dir, mut engine) = open(source, true);
    let arm = engine.armed_deadline().unwrap();
    assert_eq!(engine.post_deadline(arm, 300.), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(engine.state(&["seen".into()]).unwrap(), ["599"]);
    assert_eq!(travelled(&mut engine, "port"), [0., 361.]);

    let growth = &engine.turns(1)[0];
    let detail = engine.detail(growth.index).unwrap();
    assert_eq!(detail.handler.as_deref(), Some("grow"));
    assert_eq!(detail.old, [Some("false".into()), Some("50".into())]);
    let assignments: Vec<_> = growth
        .writes
        .iter()
        .map(|write| {
            let start = write.source.expect("assignment site").start as usize;
            source[start..].lines().next().unwrap()
        })
        .collect();
    assert_eq!(assignments, ["tall = true", "h = height"]);

    let (_dir, mut replay) = open(source, true);
    for turn in engine.turns(0) {
        if let Cause::ClockFired(firing) = turn.cause {
            assert_eq!(replay.replay_clock_step(&firing), Verdict::Accepted);
        }
    }
    assert_eq!(replay.turns(0), engine.turns(0));
}

#[test]
fn a_resize_refresh_pauses_the_seek_at_the_timers_deadline() {
    let source = r#"type Item = { id: number }
source getItem() -> Item:
  url "https://fixture.example/item"
component App:
  resource item = getItem() as shape Item else empty()
  state tall = false
  task first mount:
    after(10, grow)
  action grow:
    tall = true
  action sized(width: number, height: number):
    if height > 50:
      refresh item
  view:
    column:
      column resize=sized width=200 height=(tall ? 100 : 50)
"#;
    let (_dir, mut engine) = open(source, true);
    let resume = engine.test_clock(TestClock::Advance(12.)).unwrap();
    assert_eq!(engine.turns(1)[0].released.len(), 1);
    assert_eq!(engine.now_ms(), 10.);
    assert_eq!(
        resume,
        Some(TestClock::Resume {
            until_ms: 12.,
            fired: 1
        })
    );
}

#[test]
fn a_resize_can_mount_an_image_whose_error_changes_the_size_again() {
    let source = r#"component App:
  state mounted = false
  state h = 0
  state failed = false
  action show:
    mounted = true
  action sized(width: number, height: number):
    h = height
  action fail(message: string):
    failed = true
  view:
    column:
      button "Show" press=show testId="show"
      if mounted:
        column resize=sized width=200 height=(failed ? 120 : 40)
      if h > 0:
        image "https://unserved.invalid/icon.jpg" width=20 height=20 error=fail
"#;
    let (_dir, mut engine) = open(source, true);
    engine.test_offline_images();
    press(&mut engine, "show");
    assert_eq!(engine.state(&["h".into()]).unwrap(), ["120"]);
    let turns = engine.turns(1);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].writes.last().unwrap().value, "120");
}

#[test]
fn a_resize_skips_retired_listeners_and_detects_cycles() {
    let source = r#"component App:
  state shown = true
  state looped = false
  state calls = 0
  action hide(width: number, height: number):
    shown = false
  action count(width: number, height: number):
    calls = calls + 1
  action cycle:
    looped = true
  view:
    column:
      column height=20 resize=hide
      if shown:
        column height=10 resize=count
      if looped:
        column height=(calls % 2 + 10) resize=count
      button "Cycle" press=cycle testId="cycle"
"#;
    let (_dir, mut engine) = open(source, true);
    assert_eq!(engine.state(&["calls".into()]).unwrap(), ["0"]);
    let node = node(&mut engine, "cycle");
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::AppRefused);
}

fn press_all(engine: &mut CoreEngine, buttons: &[&str], slot: &str) -> String {
    for button in buttons {
        press(engine, button);
    }
    let shown = engine.state(&[slot.into()]).unwrap().remove(0);
    shown.trim_matches('"').into()
}

#[test]
fn each_reveal_answers_the_action_it_names_once() {
    let source = r#"component App:
  state log = ""
  state ends = 0
  state last = true
  action finished(ticket: number, outcome: string):
    log = `${log}${ticket} ${outcome}, `
  action stop:
    ends = ends + 1
  action reach:
    scrollIntoView("end", block="end", behavior="smooth", then=finished(ends))
  action both:
    scrollIntoView("start", behavior="smooth", then=finished(10))
    scrollIntoView("end", then=finished(11))
    scrollIntoView("end", behavior="smooth", then=finished(12))
    scrollIntoView("aside", then=finished(13))
  action gone:
    last = false
    scrollIntoView("end", then=finished(20))
  action plain:
    scrollIntoView("start")
  view:
    column:
      button "Reach" press=reach testId="reach"
      button "Both" press=both testId="both"
      button "Gone" press=gone testId="gone"
      button "Plain" press=plain testId="plain"
      text "Aside" id="aside"
      scroll height=100 scrollend=stop:
        column id="start" height=300 flex-shrink=0
        if last:
          column id="end" height=50 flex-shrink=0
"#;
    let (_dir, mut engine) = open(source, true);
    // The held value is the one of the call, although the move itself changes `ends`.
    let log = press_all(&mut engine, &["reach", "reach"], "log");
    assert_eq!(log, "0 arrived, 1 unchanged, ");
    let log = press_all(&mut engine, &["plain", "reach", "both"], "log");
    assert_eq!(
        log.trim_start_matches("0 arrived, 1 unchanged, "),
        "2 arrived, 10 superseded, 11 arrived, 12 unchanged, 13 unchanged, "
    );
    let log = press_all(&mut engine, &["gone"], "log");
    assert!(log.ends_with("13 unchanged, 20 removed, "), "{log}");
}

#[test]
fn a_keyed_reveal_answers_for_its_row() {
    let source = r#"component App:
  state log = ""
  action finished(key: number, outcome: string):
    log = `${log}${key} ${outcome}, `
  action reach(key: number):
    scrollIntoView("feed", key, then=finished(key))
  view:
    column:
      for key in [40, 400] key=key:
        button "Reach" press=reach(key) testId=`reach-${key}`
      list id="feed" virtualized=true height=100 width=100:
        for n in range(100) key=n:
          text `${n}` height=20
"#;
    let (_dir, mut engine) = open(source, true);
    let log = press_all(&mut engine, &["reach-40", "reach-40", "reach-400"], "log");
    assert_eq!(log, "40 arrived, 40 unchanged, 400 removed, ");
}

#[test]
fn each_reveal_of_a_turn_is_judged_by_its_own_movement() {
    let source = r#"component App:
  state log = ""
  action finished(ticket: number, outcome: string):
    log = `${log}${ticket} ${outcome}, `
  action back:
    scrollIntoView("feed", 40, behavior="smooth", then=finished(1))
    scrollIntoView("feed", 0, then=finished(2))
  action silent:
    scrollIntoView("feed", 40, behavior="smooth", then=finished(3))
    scrollIntoView("feed", 0)
  action at_once:
    scrollIntoView("feed", 40, then=finished(4))
    scrollIntoView("feed", 0, behavior="smooth", then=finished(5))
  action mixed:
    scrollIntoView("feed", 40, behavior="smooth", then=finished(6))
    scrollIntoView("row-42", then=finished(7))
  action into:
    scrollIntoView("feed", 40, offset=5, behavior="smooth", then=finished(8))
    scrollIntoView("feed", 0)
  action nowhere:
    scrollIntoView("feed", 40, offset=0 / 0, then=finished(9))
    scrollIntoView("feed", 40, offset=1 / 0, then=finished(10))
    scrollIntoView("feed", 0, then=finished(11))
  view:
    column:
      button "Back" press=back testId="back"
      button "Silent" press=silent testId="silent"
      button "At once" press=at_once testId="at-once"
      button "Mixed" press=mixed testId="mixed"
      button "Into" press=into testId="into"
      button "Nowhere" press=nowhere testId="nowhere"
      list id="feed" virtualized=true height=100 width=100:
        for n in range(100) key=n:
          text `${n}` id=`row-${n}` height=20
"#;
    let (_dir, mut engine) = open(source, true);
    for (button, expected) in [
        ("back", "1 superseded, 2 arrived, "),
        ("silent", "3 superseded, "),
        ("at-once", "4 arrived, 5 arrived, "),
        ("mixed", "6 superseded, 7 arrived, "),
        ("into", "8 arrived, "),
        ("nowhere", "9 removed, 10 removed, 11 unchanged, "),
    ] {
        let before = press_all(&mut engine, &[], "log");
        let log = press_all(&mut engine, &[button], "log");
        assert_eq!(log.strip_prefix(&before), Some(expected), "{button}");
    }
}

#[test]
fn a_reveal_from_a_resize_listener_takes_over_the_one_before_it() {
    let source = r#"component App:
  state log = ""
  state tall = false
  action finished(outcome: string):
    log = `${log}${outcome}, `
  action sized(width: number, height: number):
    if tall:
      scrollIntoView("feed", 0)
  action reach:
    tall = true
    scrollIntoView("feed", 40, behavior="smooth", then=finished)
  view:
    column:
      button "Reach" press=reach testId="reach"
      column resize=sized width=100 height=(tall ? 20 : 10)
      list id="feed" virtualized=true height=100 width=100:
        for n in range(100) key=n:
          text `${n}` height=20
"#;
    let (_dir, mut engine) = open(source, true);
    assert_eq!(press_all(&mut engine, &["reach"], "log"), "superseded, ");
}

#[test]
fn a_component_in_a_row_hears_from_its_own_reveal() {
    let source = r#"component App:
  state log = ""
  action heard(name: string, outcome: string):
    log = `${log}${name} ${outcome}, `
  view:
    column:
      PORT:
        for name in ["a", "b"] key=name:
          CHILD(name=name, tell=heard)
      // A second use makes the component's body a shared one.
      CHILD(name="c", tell=heard)

component Shelf(name: string, tell: action(string, string)):
  state opened = 0
  view:
    column flex-shrink=0:
      Card(name=name, tell=tell)

component Card(name: string, tell: action(string, string)):
  state times = 0
  action seen(outcome: string):
    let next = times + 1
    times = next
    tell(`${name}${next}`, outcome)
  action look:
    scrollIntoView(name, then=seen)
  view:
    button name press=look id=name height=20 flex-shrink=0 testId=`look-${name}`

component Curry(name: string, tell: action(string, string)):
  view:
    column flex-shrink=0:
      Plain(name=name, tell=tell(name))

component Plain(name: string, tell: action(string)):
  action look:
    scrollIntoView(name, then=tell)
  view:
    button name press=look id=name height=20 flex-shrink=0 testId=`look-${name}`

component Direct(name: string, tell: action(string, string)):
  action look:
    if name != "":
      scrollIntoView(name, then=tell(name))
  view:
    button name press=look id=name height=20 flex-shrink=0 testId=`look-${name}`
"#;
    let counted = "b1 arrived, b2 unchanged, a1 arrived, ";
    let named = "b arrived, b unchanged, a arrived, ";
    for port in [
        "scroll height=30",
        "list virtualized=true height=30 width=100",
    ] {
        for (child, expected) in [
            ("Card", counted),
            ("Shelf", counted),
            ("Direct", named),
            ("Curry", named),
        ] {
            let source = source.replace("PORT", port).replace("CHILD", child);
            let (_dir, mut engine) = open(&source, true);
            let log = press_all(&mut engine, &["look-b", "look-b", "look-a"], "log");
            assert_eq!(log, expected, "{child} in {port}");
        }
    }
}

/// A row 200 wide whose swipe has a button of 100 and hears `events`.
fn swipe(events: &str) -> (tempfile::TempDir, CoreEngine) {
    let source = format!(
        r#"component App:
  state muted = false
  state n = 1
  state left = 999
  state log = ""
  action moved(x: number, y: number):
    left = x
    n = 0.5
  action mute:
    muted = true
  action turned(e: ToggleEvent):
    log = `${{log}}${{range(n).join("")}}${{e.newState}} `
  view:
    column:
      column inert=muted:
        scroll swipeContent="content" swipeTrailing=SwipeActions(ids=["flag"]) width=200 height=60 {events} testId="row":
          row id="content" width=200 height=50 flex-shrink=0:
            text "Row"
          button "Flag" id="flag" width=100 height=50 flex-shrink=0 press=mute
      text `${{left}}:${{log}}` testId="log"
"#
    );
    open(&source, true)
}

fn log(engine: &mut CoreEngine) -> String {
    let node = node(engine, "log");
    let Ok(Answered::Texts(parts)) = engine.sync(Question::Text { node }) else {
        panic!("expected text");
    };
    parts.concat()
}

#[test]
fn an_authored_scroll_opens_and_closes_a_swipe_that_takes_input() {
    let (_dir, mut engine) = swipe("toggle=turned");
    scroll(&mut engine, "row", ScrollMotion::End);
    assert_eq!(log(&mut engine), "999:0open ");
    scroll(&mut engine, "row", ScrollMotion::Start);
    assert_eq!(log(&mut engine), "999:0open 0closed ");

    let (_dir, mut engine) = swipe("scrollend=mute toggle=turned");
    scroll(&mut engine, "row", ScrollMotion::End);
    assert_eq!(log(&mut engine), "999:", "`scrollend` made the row inert");
}

#[test]
fn a_refused_swipe_toggle_keeps_what_the_authored_scroll_committed() {
    let (_dir, mut engine) = swipe("scroll=moved toggle=turned");
    scroll(&mut engine, "row", ScrollMotion::End);
    assert!(!engine.turns(0).last().unwrap().writes.is_empty());
    assert_eq!(log(&mut engine), "100:");
}

#[test]
fn hidden_text_reports_false_on_mount_and_when_hidden_again() {
    let source = r#"component App:
  state visible = false
  state reports = ""
  action record(cut: bool):
    reports = `${reports}${cut},`
  action toggle:
    visible = !visible
  view:
    column:
      column display=(visible ? "flex" : "none"):
        text "one two three four" width=60 height=80 font-size=16 line-clamp=2 truncationchange=record
      button "Toggle" press=toggle testId="toggle"
"#;
    let (_dir, mut engine) = open(source, true);
    let reports = ["reports".into()];
    assert_eq!(engine.state(&reports).unwrap(), [r#""false,""#]);
    press(&mut engine, "toggle");
    press(&mut engine, "toggle");
    assert_eq!(engine.state(&reports).unwrap(), [r#""false,true,false,""#]);
}

#[test]
fn authored_text_reports_line_and_width_limits() {
    for (width, style, expected) in [
        (60, "line-clamp=2", true),
        (110, "line-clamp=2", false),
        (110, r#"line-clamp=2 white-space="nowrap""#, false),
        (
            110,
            r#"line-clamp=2 white-space="pre" text-overflow="ellipsis" overflow="visible""#,
            false,
        ),
        (
            110,
            r#"line-clamp=2 white-space="nowrap" overflow="hidden" text-overflow="clip""#,
            false,
        ),
        (
            110,
            r#"line-clamp=2 white-space="pre" overflow="hidden" text-overflow="ellipsis""#,
            true,
        ),
        (
            0,
            r#"white-space="nowrap" overflow="hidden" text-overflow="ellipsis""#,
            false,
        ),
    ] {
        let source = format!(
            r#"component App:
  state reports = ""
  action record(cut: bool):
    reports = `${{reports}}${{cut}},`
  view:
    text "one two three four" width={width} height=80 font-size=16 {style} truncationchange=record
"#
        );
        let (_dir, engine) = open(&source, true);
        assert_eq!(
            engine.state(&["reports".into()]).unwrap(),
            [format!(r#""{expected},""#)],
            "{style}"
        );
    }
}

/// A windowed strip of 2,000 squares and an application that hears it.
const STRIP: &str = r#"component App:
  state count = 2000
  state left = 0 - 1
  state top = 0 - 1
  state first = ""
  state wide = 0
  state pages = 0
  action moved(x: number, y: number, e: ScrollEvent):
    left = x
    top = y
    first = e.firstVisibleKey ?? ""
    wide = e.scrollWidth
  action more:
    pages = pages + 1
  action jump:
    scrollIntoView("strip", 1500, inline="start")
  action near:
    scrollIntoView("strip", 1502)
  view:
    column width="100%":
      list id="strip" testId="strip" listStyle="none" virtualized=true display="flex" width="100%" height=96 gap=8 estimated-item-width=96 scroll=moved reachend=more:
        for i in range(count) key=i:
          view width=96 height=96 testId=`item-${i}`
      button "Jump" press=jump testId="jump"
      button "Near" press=near testId="near"
"#;

#[test]
fn a_horizontal_list_scrolls_reveals_and_reports_along_its_row() {
    let (_dir, mut engine) = open(STRIP, true);
    let port = node(&mut engine, "strip");
    assert_eq!(engine.test_scroll_horizontal(port), Some(true));
    let built = |engine: &mut CoreEngine| {
        let mut shown = Vec::new();
        for i in 0..2000 {
            let test_id = format!("item-{i}");
            if let Ok(Answered::Node(Some(_))) = engine.sync(Question::Find { test_id }) {
                shown.push(i);
            }
        }
        shown
    };
    let heard = |engine: &CoreEngine| {
        let names = ["left", "top", "first", "wide", "pages"].map(String::from);
        engine.state(&names).unwrap().join(" ")
    };
    let width = f64::from(DEFAULT_VIEWPORT.width);
    let content = 2000. * 104. - 8.;
    assert!(built(&mut engine).len() < 20);

    scroll(&mut engine, "strip", ScrollMotion::Offset(1050.));
    assert_eq!(travelled(&mut engine, "strip"), [1050., 0.]);
    assert_eq!(heard(&engine), format!("1050 0 \"10\" {content} 0"));

    press(&mut engine, "jump");
    assert_eq!(travelled(&mut engine, "strip"), [156_000., 0.]);
    let shown = built(&mut engine);
    assert!(shown.contains(&1500) && shown.len() < 20, "{shown:?}");
    // An item in view stays where it is, as `inline` is `nearest` unless a call names it.
    press(&mut engine, "near");
    assert_eq!(travelled(&mut engine, "strip"), [156_000., 0.]);

    scroll(&mut engine, "strip", ScrollMotion::End);
    assert_eq!(travelled(&mut engine, "strip"), [content - width, 0.]);
    assert!(built(&mut engine).len() < 20);
    assert!(heard(&engine).ends_with(" 1"));
}

#[test]
fn a_strip_from_the_right_mirrors_one_from_the_left() {
    let places = |direction: &str| {
        let row = r#"column width="100%" direction=(leftward ? "rtl" : "ltr")"#;
        // The end edge keeps 20 points clear, and an item 5 more.
        let end = if direction == "rtl" { "left" } else { "right" };
        let source = STRIP
            .replace(r#"column width="100%""#, row)
            .replace(
                "  view:",
                &format!(
                    "  state leftward = {}\n  action turn:\n    leftward = !leftward\n  action both:\n    leftward = !leftward\n    scrollIntoView(\"strip\", 700, inline=\"start\")\n  action last:\n    scrollIntoView(\"strip\", 1500, inline=\"end\")\n  action mark:\n    scrollIntoView(\"mark-1499\", inline=\"start\")\n  action close:\n    scrollIntoView(\"mark-1500\", inline=\"end\")\n  view:",
                    direction == "rtl"
                ),
            )
            .replace(
                " scroll=moved",
                &format!(" scroll-padding-{end}=20 scroll=moved"),
            )
            .replace(
                "view width=96",
                &format!("view id=`mark-${{i}}` scroll-margin-{end}=5 width=96"),
            )
            + "      button \"Turn\" press=turn testId=\"turn\"\n      button \"Both\" press=both testId=\"both\"\n      button \"Last\" press=last testId=\"last\"\n      button \"Mark\" press=mark testId=\"mark\"\n      button \"Close\" press=close testId=\"close\"\n";
        let (_dir, mut engine) = open(&source, true);
        let sign = if direction == "rtl" { -1. } else { 1. };
        let mut seen = Vec::new();
        let see_from = |engine: &mut CoreEngine, item: u32, direction: &str| {
            let item = node(engine, &format!("item-{item}"));
            let mut scene = exact_scene::Producer::new(1, 1).unwrap();
            scene.walked(engine.walk().unwrap().unwrap()).unwrap();
            let (x, _, width, _) = scene.snapshot().window_frame(item).unwrap();
            let left = f64::from(x) - travelled(engine, "strip")[0];
            let right = f64::from(DEFAULT_VIEWPORT.width) - left - f64::from(width);
            if direction == "rtl" {
                right
            } else {
                left
            }
        };
        let see = |engine: &mut CoreEngine, item| see_from(engine, item, direction);
        seen.push(see(&mut engine, 0));
        seen.push(see(&mut engine, 1));
        press(&mut engine, "jump");
        seen.push(see(&mut engine, 1500));
        for by in [250., -90.] {
            scroll(&mut engine, "strip", ScrollMotion::By(by * sign));
            seen.push(see(&mut engine, 1502));
        }
        let heard = engine.state(&["left".into()]).unwrap()[0].parse::<f64>();
        seen.push(heard.unwrap() * sign);
        press(&mut engine, "last");
        seen.push(f64::from(DEFAULT_VIEWPORT.width) - see(&mut engine, 1500));
        // The same items by their element's id.
        press(&mut engine, "mark");
        seen.push(see(&mut engine, 1499));
        press(&mut engine, "close");
        seen.push(f64::from(DEFAULT_VIEWPORT.width) - see(&mut engine, 1500));
        let end = scroll(&mut engine, "strip", ScrollMotion::End);
        seen.push(see(&mut engine, 1999));
        let at = if direction == "rtl" {
            end - 1050.
        } else {
            1050.
        };
        scroll(&mut engine, "strip", ScrollMotion::Offset(at));
        seen.push(see(&mut engine, 10));
        // A change of direction keeps the first visible item where it is from the start edge.
        let turned = if direction == "rtl" { "ltr" } else { "rtl" };
        for direction in [turned, direction] {
            press(&mut engine, "turn");
            seen.push(see_from(&mut engine, 10, direction));
        }
        press(&mut engine, "both");
        seen.push(see_from(&mut engine, 700, turned));
        seen
    };
    let left = places("ltr");
    assert_eq!(left[..5], [0., 104., 0., -42., 48.]);
    assert_eq!(left[6], 96. + 20. + 5.);
    assert_eq!(left[7..9], [0., 96. + 20. + 5.]);
    // The turned strip starts at the edge with the padding and the item's margin.
    assert_eq!(left[10..], [-10., -10., -10., 20. + 5.]);
    assert_eq!(places("rtl"), left);
}

#[test]
fn interactive_save_repaints_conditional_text_without_changing_the_program() {
    let source = r#"component Reviews:
  state tab = "details"
  state count = 1
  state draft = ""
  action edit(value: string):
    draft = value
  action one:
    count = 1
  action pick:
    tab = "reviews"
    count = count + 1
  view:
    column:
      button "Reviews" press=pick testId="tab"
      button "One" press=one testId="one"
      text (tab == "details" ? "Details" : tab == "stock" ? "Stock" : "Rated")
      text (count == 1 ? "1 review" : `${count} reviews`)
      input value=draft input=edit testId="draft" aria-label="Draft"
      scroll width=200 height=60 testId="list":
        column height=300 flex-shrink=0
"#;
    let (_dir, mut engine) = open(source, true);
    press(&mut engine, "tab");
    let draft = node(&mut engine, "draft");
    run(
        &mut engine,
        Event::Text {
            node: draft,
            text: "Unsaved".into(),
        },
    );
    scroll(&mut engine, "list", ScrollMotion::Offset(85.));
    let check = |engine: &mut CoreEngine, label: &str, count: &str| {
        let screen = engine.screen().unwrap();
        assert!(screen.iter().any(|text| text == label), "{screen:?}");
        assert!(screen.iter().any(|text| text == count), "{screen:?}");
        assert_eq!(node(engine, "draft"), draft);
        assert_eq!(engine.state(&["draft".into()]).unwrap(), [r#""Unsaved""#]);
        assert_eq!(travelled(engine, "list"), [0., 85.]);
    };
    check(&mut engine, "Rated", "2 reviews");

    let saved = source
        .replace("Rated", "Top rated")
        .replace(" review", " rating");
    let plan = |s: &str| contract::compile(s).unwrap().encode();
    engine.replace_presentation(&plan(&saved)).unwrap();
    check(&mut engine, "Top rated", "2 ratings");
    for incompatible in [
        saved.replace("== 1", "== 2"),
        saved.replace("== \"stock\"", "== \"other\""),
        saved.replace("+ 1", "+ 2"),
        saved.replace("column:", "row:"),
    ] {
        assert!(engine.replace_presentation(&plan(&incompatible)).is_err());
    }
    check(&mut engine, "Top rated", "2 ratings");
    press(&mut engine, "tab");
    check(&mut engine, "Top rated", "3 ratings");
    press(&mut engine, "one");
    check(&mut engine, "Top rated", "1 rating");
}

/// The programs are the same after this save, but the progress value has moved to the
/// bytes of the other width.
#[test]
fn interactive_save_refuses_styles_that_move_retained_code() {
    let source = r#"component App:
  view:
    column:
      box width=5 height=9
      box width=6 height=9
      progress value=6 max=9 aria-label="Done"
"#;
    let (_dir, mut engine) = open(source, true);
    let save = |first: u8, second: u8| {
        let saved = source
            .replace("width=5", &format!("width={first}"))
            .replace("width=6 height", &format!("width={second} height"));
        contract::compile(&saved).unwrap().encode()
    };
    let error = engine.replace_presentation(&save(6, 5)).unwrap_err();
    assert!(error.contains("code addresses changed"), "{error}");
    engine.replace_presentation(&save(5, 6)).unwrap();
}

#[test]
fn report_axis_for_an_authored_drag_follows_the_strip() {
    let (_dir, mut engine) = open(
        r#"component App:
  state last = 0
  state tall = false
  action resize:
    tall = !tall
  action moved(x: number, y: number, e: ScrollEvent):
    last = e.scrollLeft
  view:
    column:
      scroll width=200 height=50 overflow="auto" scroll=moved testId="strip":
        view width=320 height=(tall ? 150 : 50) flex-shrink=0
      button "Resize" press=resize testId="resize"
"#,
        true,
    );
    let strip = node(&mut engine, "strip");
    let maximum = scroll(&mut engine, "strip", ScrollMotion::By(50.));
    assert_eq!(
        (maximum, travelled(&mut engine, "strip")),
        (120., [50., 0.])
    );
    assert_eq!(engine.test_scroll_horizontal(strip), Some(true));
    assert!(engine.reports_scroll_x(strip));
    assert_eq!(engine.state(&["last".into()]).unwrap(), ["50"]);
    press(&mut engine, "resize");
    assert_eq!(engine.test_scroll_horizontal(strip), Some(false));
    assert_eq!(travelled(&mut engine, "strip"), [50., 0.]);
}

#[test]
fn report_axis_keeps_authored_offsets_on_resize() {
    let (_dir, mut engine) = open(
        r#"component App:
  state tall = false
  action resize:
    tall = !tall
  view:
    column:
      scroll width=200 height=50 overflow="auto" scrollLeft=40 testId="strip":
        view width=320 height=(tall ? 150 : 50) flex-shrink=0
      button "Resize" press=resize testId="resize"
"#,
        true,
    );
    assert_eq!(travelled(&mut engine, "strip"), [40., 0.]);
    press(&mut engine, "resize");
    assert_eq!(travelled(&mut engine, "strip"), [40., 0.]);
}

#[test]
fn bottom_content_insets_extend_travel_and_keep_the_reader_at_the_end() {
    let source = r##"component App:
  state step = 0
  action next:
    step = step + 1
  view:
    column:
      button "Change" testId="next" press=next
      column height=300 position="relative":
        scroll id="books" testId="books" height=300 scrollTop=0 -exact-scroll-content-inset="0 0 80px" -exact-scroll-vertical-indicator-insets="0 0 90px":
          column height=500 flex-shrink=0
        if step < 2:
          column position="absolute" bottom=0 height=(step == 0 ? 40 : 60) -exact-scroll-content-inset="bottom #books 8px"
"##;
    let (_dir, mut engine) = open(source, true);
    assert_eq!(scroll(&mut engine, "books", ScrollMotion::By(600.)), 328.);
    assert_eq!(travelled(&mut engine, "books"), [0., 328.]);
    press(&mut engine, "next");
    assert_eq!(travelled(&mut engine, "books"), [0., 348.]);
    press(&mut engine, "next");
    assert_eq!(travelled(&mut engine, "books"), [0., 280.]);
}

#[test]
fn indicator_insets_leave_the_document_end_alone() {
    let source = r#"component App:
  view:
    column height=300:
      scroll testId="books" height=300 -exact-scroll-vertical-indicator-insets="0 0 80px":
        column height=500 flex-shrink=0
"#;
    let (_dir, mut engine) = open(source, true);
    assert_eq!(scroll(&mut engine, "books", ScrollMotion::End), 200.);
}

#[test]
fn a_changed_bottom_margin_preserves_an_interior_offset_and_clamps_a_request() {
    let source = r#"component App:
  state inset = false
  action toggle:
    inset = !inset
  view:
    column:
      button "Change" testId="toggle" press=toggle
      scroll testId="books" height=300 scrollTop=500 -exact-scroll-content-inset=(inset ? "0 0 -20px" : "0 0 80px"):
        column height=500 flex-shrink=0
"#;
    let (_dir, mut engine) = open(source, true);
    assert_eq!(travelled(&mut engine, "books"), [0., 280.]);
    scroll(&mut engine, "books", ScrollMotion::Offset(120.));
    press(&mut engine, "toggle");
    assert_eq!(travelled(&mut engine, "books"), [0., 120.]);
    assert_eq!(scroll(&mut engine, "books", ScrollMotion::End), 180.);
}

#[test]
fn bottom_inset_uses_free_space_before_adding_travel() {
    let (_dir, mut engine) = open(
        r#"component App:
  view:
    column:
      scroll testId="fits" height=300 scrollTop=500 -exact-scroll-content-inset="0 0 80px":
        column height=220 flex-shrink=0
      scroll testId="over" height=300 -exact-scroll-content-inset="0 0 100px":
        column height=220 flex-shrink=0
"#,
        true,
    );
    assert_eq!(travelled(&mut engine, "fits"), [0., 0.]);
    assert_eq!(scroll(&mut engine, "over", ScrollMotion::End), 20.);
}

#[test]
fn bottom_inset_cannot_enable_a_clipped_axis() {
    for overflow in ["hidden", "clip"] {
        let source = format!(
            r#"component App:
  view:
    column:
      scroll testId="books" height=300 overflow="{overflow}" scrollTop=500 -exact-scroll-content-inset="0 0 80px":
        column height=300 flex-shrink=0
"#
        );
        let (_dir, mut engine) = open(&source, true);
        assert_eq!(travelled(&mut engine, "books"), [0., 0.]);
    }
}

#[test]
fn bottom_inset_metrics_match_the_settled_offset() {
    let source = r#"component App:
  state seen = ""
  action read:
    seen = (match scrollMetrics("books") { case some(m) => `${m.scrollTop} ${m.clientHeight} ${m.scrollHeight}`, case none => "none" })
  view:
    column:
      button "Read" testId="read" press=read
      text seen testId="log"
      scroll id="books" testId="books" height=300 -exact-scroll-content-inset="0 0 80px":
        column height=500 flex-shrink=0"#;
    let check = |app: &str, expected: &str| {
        let (_dir, mut engine) = open(app, true);
        scroll(&mut engine, "books", ScrollMotion::End);
        press(&mut engine, "read");
        assert_eq!(log(&mut engine), expected);
    };
    check(source, "280 220 500");
    let negative = source.replace("80px", "-20px");
    check(&negative, "180 320 500");
    check(&negative.replace("500", "220"), "0 320 320");
    let bar = format!(
        "{source}\n      column height=40 -exact-scroll-content-inset=\"bottom #books 8px\"\n"
    );
    check(&bar, "328 172 500");
    let list = source
        .replace(
            "scroll id",
            "list virtualized=true estimated-item-height=50 listStyle=\"none\" id",
        )
        .replace(
            "column height=500 flex-shrink=0",
            "for i in range(10) key=i:\n          view height=50",
        );
    check(&list, "200 300 500");
}

#[test]
fn bottom_inset_can_supply_the_second_axis() {
    let (_dir, mut engine) = open(
        r#"component App:
  state step = 0
  action resize:
    step = step + 1
  view:
    column:
      button "Resize" testId="resize" press=resize
      scroll testId="books" width=200 height=300 overflow="auto" scrollLeft=60 scrollTop=500 -exact-scroll-content-inset=(step == 0 ? "0 0 80px" : step == 2 ? "0px" : "0 0 100px"):
        column width=400 height=300 flex-shrink=0
"#,
        true,
    );
    assert_eq!(travelled(&mut engine, "books"), [60., 80.]);
    press(&mut engine, "resize");
    assert_eq!(travelled(&mut engine, "books"), [60., 100.]);
    for _ in 0..2 {
        press(&mut engine, "resize");
        assert_eq!(travelled(&mut engine, "books"), [60., 0.]);
    }
    let books = node(&mut engine, "books");
    assert_eq!(engine.test_scroll_horizontal(books), Some(true));
    run(
        &mut engine,
        Event::Pan {
            node: books,
            by: [-30., -80.],
        },
    );
    assert_eq!(travelled(&mut engine, "books"), [90., 80.]);
}

#[test]
fn bottom_inset_does_not_follow_an_append() {
    let source = r#"component App:
  state grew = false
  action next:
    grew = true
  view:
    column:
      button "Change" testId="next" press=next
      scroll testId="books" height=300 -exact-scroll-content-inset="0 0 100px":
        column height=(grew ? 250 : 220) flex-shrink=0
"#;
    let (_dir, mut engine) = open(source, true);
    assert_eq!(scroll(&mut engine, "books", ScrollMotion::End), 20.);
    press(&mut engine, "next");
    assert_eq!(travelled(&mut engine, "books"), [0., 20.]);
    assert_eq!(scroll(&mut engine, "books", ScrollMotion::End), 50.);
}
