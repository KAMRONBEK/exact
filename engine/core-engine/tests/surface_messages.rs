//! W1 verification of `postMessage(text, target)` draining and `exactSurface("world")` updates
//! on `CoreEngine` (`LLP 1221.000` D4.3).

use exact_core_engine::{CoreEngine, HostInputs, SurfaceMessage};
use exact_core_plan::StyleColumn;
use exact_engine_api::{Answered, Engine, Event, Question, StyledPlatform, Verdict, Viewport};
use exact_plan::Plan;
use exact_scene::{Acknowledgement, Metrics};
use std::path::Path;

struct FixedMeasure;
impl StyledPlatform for FixedMeasure {
    fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> Metrics {
        let width = match r.width {
            exact_scene::text::AxisOffer::Definite(w) => w,
            exact_scene::text::AxisOffer::MinContent => 0.0,
            exact_scene::text::AxisOffer::MaxContent => f32::INFINITY,
        };
        let text: String = r.runs.iter().map(|run| run.text.as_ref()).collect();
        let size = r.runs[0].style.font_size;
        let advance = size * 0.5;
        let per_line = ((width / advance).floor() as usize).max(1);
        let (mut widest, mut lines) = (0, 0);
        for line in text.split('\n') {
            let chars = line.chars().count();
            widest = widest.max(chars.min(per_line));
            lines += chars.max(1).div_ceil(per_line);
        }
        Metrics::new(
            (advance * widest as f32).min(width),
            size * 1.25 * lines as f32,
            size * 0.75,
        )
    }
}

fn present(engine: &mut CoreEngine) {
    if let Some(rev) = engine.take_revision().unwrap() {
        assert_eq!(
            engine.acknowledge(Acknowledgement {
                session: rev.header.session,
                generation: rev.header.generation,
                revision: rev.header.revision,
            }),
            Verdict::Accepted
        );
    }
}

fn boot_contract(rel: &str) -> CoreEngine {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    let plan = Plan::decode(&contract::compile_path(&path).unwrap().encode()).unwrap();
    boot_plan(plan)
}

fn boot_plan(plan: Plan) -> CoreEngine {
    let missing = exact_core_link::admit(&plan).unwrap().missing;
    assert!(missing.is_empty(), "admit: {missing:?}");
    let mut engine = CoreEngine::new(plan, 1, inputs()).unwrap();
    engine.open("/").unwrap();
    present(&mut engine);
    engine
}

fn inputs() -> HostInputs {
    HostInputs {
        viewport: Viewport {
            width: 1280.0,
            height: 800.0,
            font: 16.0,
        },
        platform: Box::new(FixedMeasure),
        column: StyleColumn::Web,
    }
}

fn tap(engine: &mut CoreEngine, test_id: &str) {
    let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find {
        test_id: test_id.into(),
    }) else {
        panic!("expected node with testId={test_id}");
    };
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    present(engine);
}

fn check_fifo_order(actual: &[SurfaceMessage], expected: &[(&str, &str)]) -> Result<(), String> {
    let want: Vec<SurfaceMessage> = expected
        .iter()
        .map(|(target, text)| SurfaceMessage {
            target: (*target).into(),
            text: (*text).into(),
        })
        .collect();
    if actual == want.as_slice() {
        Ok(())
    } else {
        Err(format!("surface messages {actual:?} != expected {want:?}"))
    }
}

#[test]
fn surface_readers_commit_together_and_can_retry_a_refused_record() {
    let plan = contract::compile(
        r#"type Shelf = { label: string }
type Item = { count: number }
component App:
  resource shelf = exactSurface("shelf") as shape Shelf
  resource name = exactSurface("item") as shape Shelf
  resource item = exactSurface("item") as shape Item
  derive share = 10 / (item.count - 5)
  view:
    text `${shelf.label}/${name.label}/${share}` testId="selected"
"#,
    )
    .unwrap();
    let mut ui = boot_plan(Plan::decode(&plan.encode()).unwrap());
    let mut report = |key: &str, json: Option<&str>, verdict: Verdict, shown: &str| {
        assert_eq!(ui.set_surface_record(key, json), verdict);
        present(&mut ui);
        let node = node(&mut ui, "selected");
        let Ok(Answered::Texts(text)) = ui.sync(Question::Text { node }) else {
            panic!("missing selection")
        };
        assert_eq!(text, [shown]);
    };
    let shelf = Some(r#"{"label":"A"}"#);
    let valid = Some(r#"{"label":"Book","count":7}"#);
    let refused = Some(r#"{"label":"Map","count":5}"#);
    let invalid = Some(r#"{"label":42,"count":6}"#);
    report("shelf", shelf, Verdict::Accepted, "A//-2");
    report("item", valid, Verdict::Accepted, "A/Book/5");
    report("item", refused, Verdict::CommitRefused, "A/Book/5");
    report("item", refused, Verdict::CommitRefused, "A/Book/5");
    report("item", invalid, Verdict::AppRefused, "A/Book/5");
    report("item", valid, Verdict::Accepted, "A/Book/5");
    report("item", None, Verdict::Accepted, "A//-2");
}

#[test]
fn a_timer_posts_to_the_world_without_another_input() {
    for edit in ["", "    label = \"sent\"\n"] {
        let source = format!(
            r#"component App:
  state label = "ready"
  action measure:
{edit}    postMessage("layout", "world")
    postMessage("roll", "world")
  task measureLayout mount:
    after(16, measure)
  view:
    canvas surface=world() width=200 height=200:
      text label
"#
        );
        let mut engine = boot_plan(contract::compile(&source).unwrap());
        assert_eq!(
            engine.post(Event::Clock { by_ms: Some(16.) }),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Accepted);
        present(&mut engine);
        let first = engine
            .pop_surface_message()
            .expect("timer command before a tap");
        check_fifo_order(&[first], &[("world", "layout")]).unwrap();
        check_fifo_order(&engine.take_surface_messages(), &[("world", "roll")]).unwrap();
        assert_eq!(engine.pop_surface_message(), None);
    }
}

#[test]
fn the_first_task_can_post_before_a_timer_changes_the_hud() {
    let source = r#"component App:
  state label = "ready"
  action start:
    postMessage("start", "world")
  action resize:
    label = "resized"
    postMessage("layout", "world")
  task startup when true key=1:
    change(start)
  task measureLayout mount:
    after(16, resize)
  view:
    canvas surface=world() width=200 height=200:
      text label
"#;
    let mut engine = boot_plan(contract::compile(source).unwrap());
    for (by_ms, text) in [(0., "start"), (16., "layout")] {
        assert_eq!(
            engine.post(Event::Clock { by_ms: Some(by_ms) }),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Accepted);
        present(&mut engine);
        check_fifo_order(&engine.take_surface_messages(), &[("world", text)]).unwrap();
    }
}

#[test]
fn taps_and_a_timer_share_one_fifo() {
    let source = r#"component App:
  action tick:
    postMessage("timer", "world")
  action tapWorld:
    postMessage("tap", "world")
  task measureLayout mount:
    after(16, tick)
  view:
    canvas surface=world() width=200 height=200:
      button "Send" press=tapWorld testId="send"
"#;
    let mut engine = boot_plan(contract::compile(source).unwrap());
    tap(&mut engine, "send");
    assert_eq!(
        engine.post(Event::Clock { by_ms: Some(16.) }),
        Verdict::Queued
    );
    assert_eq!(engine.run(), Verdict::Accepted);
    present(&mut engine);
    let first = engine.pop_surface_message().unwrap();
    let second = engine
        .pop_surface_message()
        .expect("timer before the next tap");
    tap(&mut engine, "send");
    let third = engine.pop_surface_message().unwrap();
    assert_eq!(engine.pop_surface_message(), None);
    check_fifo_order(
        &[first, second, third],
        &[("world", "tap"), ("world", "timer"), ("world", "tap")],
    )
    .unwrap();
}

fn node(engine: &mut CoreEngine, test_id: &str) -> u32 {
    let test_id = test_id.into();
    match engine.sync(Question::Find { test_id }) {
        Ok(Answered::Node(Some(node))) => node,
        found => panic!("no node: {found:?}"),
    }
}

/// Each argument's name, type and value.
fn args(engine: &CoreEngine, node: u32) -> Vec<(String, String, Vec<u8>)> {
    let generation = engine.node_generation(node).unwrap();
    assert_eq!(engine.surface_args(node, generation + 1), None);
    let bytes = engine.surface_args(node, generation).unwrap();
    let (mut fields, mut rest) = (vec![], &bytes[..]);
    while let Some((length, tail)) = rest.split_first_chunk() {
        let (field, tail) = tail.split_at(u32::from_le_bytes(*length) as usize);
        fields.push(field.to_vec());
        rest = tail;
    }
    let text = |bytes: &Vec<u8>| String::from_utf8(bytes.clone()).unwrap();
    let rows = fields.chunks(3);
    rows.map(|row| (text(&row[0]), text(&row[1]), row[2].clone()))
        .collect()
}

#[test]
fn a_surface_gets_the_arguments_of_its_own_canvas_after_each_turn() {
    let source = r#"type Row = {
  id: string,
  level: number,
}

component App:
  state level = 0.25
  state rows: Row[] = [Row(id="own", level=0.25)]
  action raise:
    level = 0.75
    rows = [Row(id="own", level=0.75)]
  view:
    column:
      Gauge(level=level, side="alone")
      for row in ["left", "right"] key=row:
        canvas surface=meter(level=level, side=row, on=(level > 0.5)) width=20 height=20 testId=row
      for row in ["inner"] key=row:
        Gauge(level=level, side=row)
      for row in rows key=row.id:
        canvas surface=meter(level=row.level, side=row.id, on=(level > 0.5)) width=20 height=20 testId=row.id
      button "Raise" press=raise testId="raise"

component Gauge(level: number, side: string):
  view:
    canvas surface=meter(level=level, side=side, on=(level > 0.5)) width=20 height=20 testId=side
"#;
    let mut engine = boot_plan(contract::compile(source).unwrap());
    let sides = ["alone", "left", "right", "inner", "own"];
    let nodes = sides.map(|test_id| node(&mut engine, test_id));
    for level in [0.25f64, 0.75] {
        for (node, side) in nodes.into_iter().zip(sides) {
            let expected = [
                ("level", "number", level.to_le_bytes().to_vec()),
                ("side", "string", side.into()),
                ("on", "boolean", vec![u8::from(level > 0.5)]),
            ]
            .map(|(name, kind, value)| (name.into(), kind.into(), value));
            assert_eq!(args(&engine, node), expected);
        }
        let shown = engine.shown_surfaces().into_iter();
        let shown = shown.map(|(node, generation, name, bytes)| {
            assert_eq!(engine.surface_args(node, generation), Some(bytes));
            (node, name)
        });
        let canvases = nodes.map(|node| (node, "meter".into()));
        assert_eq!(shown.collect::<Vec<_>>(), canvases);
        tap(&mut engine, "raise");
    }
}

#[test]
fn a_list_of_numbers_reaches_the_surface_as_its_numbers() {
    let source = r#"component App:
  state level = 0.25
  view:
    canvas surface=fog(tint=[level, 1], names=["a"]) width=20 height=20 testId="fog"
"#;
    let mut engine = boot_plan(contract::compile(source).unwrap());
    let fog = node(&mut engine, "fog");
    let tint = [0.25f64, 1.0].map(f64::to_le_bytes).concat();
    let expected = [("tint", tint), ("names", vec![])];
    let expected = expected.map(|(name, value)| (name.into(), "list".into(), value));
    assert_eq!(args(&engine, fog), expected);
}

#[test]
fn touch_action_says_which_scrolls_a_canvas_leaves_to_the_page() {
    let source = r#"component App:
  view:
    column:
      canvas surface=meter() width=20 height=20 testId="all"
      canvas surface=meter() width=20 height=20 touch-action="none" testId="none"
      canvas surface=meter() width=20 height=20 touch-action="auto" testId="auto"
      canvas surface=meter() width=20 height=20 touch-action="pan-x" testId="across"
      canvas surface=meter() width=20 height=20 touch-action="pan-y" testId="down"
      canvas surface=meter() width=20 height=20 touch-action="pan-left pan-y" testId="right"
      canvas surface=meter() width=20 height=20 touch-action="pan-up" testId="up"
      canvas surface=meter() width=20 height=20 touch-action="pinch-zoom" testId="zoom"
      canvas surface=meter() width=20 height=20 touch-action="manipulation" testId="tap"
"#;
    let mut engine = boot_plan(contract::compile(source).unwrap());
    for (test_id, pans) in [
        ("all", None),
        ("none", None),
        ("auto", Some(3)),
        ("across", Some(1)),
        ("down", Some(2)),
        ("right", cfg!(exact_android_canvas).then_some(3)),
        ("up", cfg!(exact_android_canvas).then_some(2)),
        ("zoom", None),
        ("tap", Some(3)),
    ] {
        let node = node(&mut engine, test_id);
        let generation = engine.node_generation(node).unwrap();
        assert_eq!(engine.surface_pans(node, generation), pans, "{test_id}");
        let directions = match test_id {
            "auto" | "tap" => Some(15),
            "across" => Some(3),
            "down" => Some(12),
            "right" => Some(13),
            "up" => Some(4),
            _ => None,
        };
        assert_eq!(
            engine.surface_pan_directions(node, generation),
            directions,
            "{test_id}"
        );
    }
}

#[test]
fn a_canvas_action_answers_its_surface() {
    let source = r#"component App:
  action hear(text: string):
    postMessage(`heard ${text}`, "meter")
  view:
    canvas surface=meter() width=20 height=20 message=hear testId="meter"
"#;
    let mut engine = boot_plan(contract::compile(source).unwrap());
    let meter = node(&mut engine, "meter");
    let generation = engine.node_generation(meter).unwrap();
    engine
        .surface_event(meter, generation, false, "tick")
        .unwrap();
    let messages = engine.take_surface_messages();
    check_fifo_order(&messages, &[("meter", "heard tick")]).unwrap();
}

#[test]
fn chronobounce_post_message_drains_fifo_and_surface_updates_hud() {
    let mut engine = boot_contract("../../apps/chronobounce/app.contract");
    assert!(engine.take_surface_messages().is_empty());

    let v = engine.set_surface_record(
        "world",
        Some(r#"{"score":42,"combo":3,"bestStreak":5,"shotsLeft":2,"chimesRemaining":1,"aimDeg":30,"shardsCarried":4,"inFlight":true,"won":false,"note":"Nice shot!"}"#),
    );
    assert_eq!(v, Verdict::Accepted);
    present(&mut engine);
    let Ok(Answered::Node(Some(score))) = engine.sync(Question::Find {
        test_id: "score".into(),
    }) else {
        panic!("expected score node");
    };
    let Ok(Answered::Texts(texts)) = engine.sync(Question::Text { node: score }) else {
        panic!("expected score text");
    };
    assert_eq!(texts, vec!["Score 42".to_owned()]);

    tap(&mut engine, "btn-aim-left");
    tap(&mut engine, "btn-fire");
    tap(&mut engine, "btn-reset");

    let drained = engine.take_surface_messages();
    assert_eq!(
        drained.len(),
        3,
        "expected 3 queued postMessage commands: {drained:?}"
    );
    assert!(drained.iter().all(|m| m.target == "world"));
    assert_eq!(drained[0].text, "aim_left");
    assert_eq!(drained[1].text, "fire");
    assert_eq!(drained[2].text, "reset");
    assert!(
        engine.take_surface_messages().is_empty(),
        "drain clears queue"
    );

    tap(&mut engine, "btn-aim-left");
    tap(&mut engine, "btn-fire");
    assert_eq!(
        engine.pop_surface_message(),
        Some(SurfaceMessage {
            target: "world".into(),
            text: "aim_left".into(),
        })
    );
    assert_eq!(
        engine.pop_surface_message(),
        Some(SurfaceMessage {
            target: "world".into(),
            text: "fire".into(),
        })
    );
    assert_eq!(engine.pop_surface_message(), None);
}

#[cfg(exact_canvas_images)]
#[test]
fn plant_life_post_message_drains_fifo_and_surface_updates_hud() {
    let mut engine = boot_contract("../../apps/plant-life/app.contract");
    assert!(engine.take_surface_messages().is_empty());

    let v = engine.set_surface_record(
        "world",
        Some(r#"{"coins":125,"heldName":"Turnip","heldCount":3,"water":4,"waterMax":5,"food":2,"foodMax":5,"bag":1,"bagValue":18,"timeLabel":"Day 2","sky":"Clear","lookName":"Golden","prompt":"Plant Seed","note":"Harvested!"}"#),
    );
    assert_eq!(v, Verdict::Accepted);
    present(&mut engine);
    let Ok(Answered::Node(Some(prompt))) = engine.sync(Question::Find {
        test_id: "prompt".into(),
    }) else {
        panic!("expected prompt node");
    };
    let Ok(Answered::Texts(texts)) = engine.sync(Question::Text { node: prompt }) else {
        panic!("expected prompt text");
    };
    assert_eq!(texts, vec!["Plant Seed".to_owned()]);

    tap(&mut engine, "btn-act");
    tap(&mut engine, "btn-water");
    tap(&mut engine, "btn-feed");
    tap(&mut engine, "btn-harvest-all");

    let drained = engine.take_surface_messages();
    check_fifo_order(
        &drained,
        &[
            ("world", "act"),
            ("world", "water"),
            ("world", "feed"),
            ("world", "harvest_all"),
        ],
    )
    .unwrap();
    assert!(
        engine.take_surface_messages().is_empty(),
        "drain clears queue"
    );
}

#[test]
fn seeded_dropped_or_reordered_surface_messages_are_refused() {
    let mut engine = boot_contract("../../apps/chronobounce/app.contract");
    tap(&mut engine, "btn-aim-left");
    tap(&mut engine, "btn-fire");
    let mut drained = engine.take_surface_messages();
    drained.reverse();
    assert!(check_fifo_order(&drained, &[("world", "aim_left"), ("world", "fire")]).is_err());
    assert!(check_fifo_order(&drained[..1], &[("world", "aim_left"), ("world", "fire")]).is_err());
}

#[test]
fn surface_record_enforces_size_limit_unread_ignore_and_duplicate_key_refusal() {
    let mut engine = boot_contract("../../apps/chronobounce/app.contract");

    // Oversized (>16 MiB) surface payload must be refused before copying.
    let huge = "x".repeat(exact_core_plan::host_facts::MAX_SURFACE_BYTES + 1);
    assert_eq!(
        engine.set_surface_record("world", Some(&huge)),
        Verdict::AppRefused
    );

    // Unread surface name is accepted without storing/copying or triggering a revision.
    assert_eq!(
        engine.set_surface_record("unread_surface", Some(r#"{"x":1}"#)),
        Verdict::Accepted
    );
    assert!(engine.take_revision().unwrap().is_none());

    // Duplicate JSON keys in a declared surface record must be refused rather than silently overwritten.
    assert_eq!(
        engine.set_surface_record("world", Some(r#"{"score": 1, "score": 2}"#)),
        Verdict::AppRefused
    );
    assert!(engine.take_revision().unwrap().is_none());
}

#[test]
fn scroll_keeps_unlabelled_canvases_in_document_order() {
    let source = r#"component App:
  view:
    scroll height=80:
      canvas surface=first() touch-action="pan-x" width=60 height=20
      canvas surface=second() touch-action="pan-y" width=60 height=20
      box height=200
"#;
    let engine = boot_plan(contract::compile(source).unwrap());
    let shown = engine.shown_surfaces();
    assert_eq!(
        shown.iter().map(|s| s.2.as_str()).collect::<Vec<_>>(),
        ["first", "second"]
    );
}

#[test]
fn apple_canvas_reads_the_current_scheme_and_accent_only_for_colours() {
    let source = r##"component App:
  view:
    column:
      view background-color="surface.board" width=20 height=20 testId="sample"
      canvas surface=board(bg=color("surface.board"), dot=color("AccentColor")) width=20 height=20 testId="board"
      canvas surface=meter(level=1) width=20 height=20 testId="meter"
"##;
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app.contract");
    std::fs::write(&app, source).unwrap();
    std::fs::write(
        dir.path().join("app.forma"),
        "forma board\n\ntheme\n  surface.board = light-dark(#123456, #abcdef80)\n",
    )
    .unwrap();
    let plan = contract::compile_path(&app).unwrap();
    let links = exact_core_plan::Links {
        native: Some(&exact_core_plan::native_tables::NativeTables::UIKIT_TEST),
        ..exact_core_link::apple_development(false, true)
    };
    let mut engine = CoreEngine::product(plan, 1, inputs(), links).unwrap();
    engine.open("/").unwrap();
    let mut scene = exact_scene::Snapshot::default();
    let revision = engine.take_revision().unwrap().unwrap();
    let h = &revision.header;
    scene.apply(&revision).unwrap();
    assert_eq!(
        engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
        Verdict::Accepted
    );
    let sample = scene
        .row::<exact_scene::Paint>(node(&mut engine, "sample"))
        .unwrap()
        .0;
    let pair = [sample.background_light, sample.background_dark];
    assert_eq!(pair, [0x123456ff, 0xabcdef80]);
    let board = node(&mut engine, "board");
    let meter = node(&mut engine, "meter");
    let generation = engine.node_generation(meter).unwrap();
    assert_eq!(
        engine.placed_surface_args(meter, generation, |_| panic!(
            "plain argument read a colour"
        )),
        engine.surface_args(meter, generation)
    );
    let generation = engine.node_generation(board).unwrap();
    for (dark, background) in [false, true].into_iter().zip(pair) {
        for (accent, dot) in [(u64::MAX, 0x010203ffu32), (0x445566ff, 0x445566ff)] {
            let actual = engine
                .placed_surface_args(board, generation, |role| match role {
                    0 => dark.into(),
                    u32::MAX => accent,
                    id => {
                        assert_eq!(
                            exact_schema::COLOR_ROLES[id as usize - 1].name,
                            "AccentColor"
                        );
                        0x010203ff
                    }
                })
                .unwrap();
            let expected = engine.shown_surfaces_with(|_, colour| {
                Some(
                    if colour.value == "AccentColor" {
                        dot
                    } else {
                        background
                    }
                    .to_be_bytes(),
                )
            });
            assert_eq!(
                actual,
                expected.iter().find(|row| row.0 == board).unwrap().3
            );
        }
    }
}

#[test]
fn apple_canvas_asks_for_each_platform_name_before_using_its_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app.contract");
    std::fs::write(&app, r#"component App:
  view:
    canvas surface=board(line=color("board.line"), dot=color("AccentColor")) width=320 height=180 testId="board"
"#).unwrap();
    std::fs::write(dir.path().join("app.forma"), "forma board

theme
  board.line = -exact-platform-color(ios systemTealColor, macos systemMintColor, web CanvasText, light-dark(#30b0c7, #40c8e0))
  AccentColor = -exact-platform-color(macos controlAccentColor, ios tintColor, #123456)
").unwrap();
    let plan = Plan::decode(&contract::compile_path(&app).unwrap().encode()).unwrap();
    let links = exact_core_plan::Links {
        native: Some(&exact_core_plan::native_tables::NativeTables::UIKIT_TEST),
        ..exact_core_link::apple_development(false, true)
    };
    let mut engine = CoreEngine::product(plan, 1, inputs(), links).unwrap();
    engine.open("/").unwrap();
    present(&mut engine);
    let board = node(&mut engine, "board");
    let generation = engine.node_generation(board).unwrap();
    for (host, line, dot) in [
        ("ios", "systemTealColor", "tintColor"),
        ("macos", "systemMintColor", "controlAccentColor"),
    ] {
        for accent in [0x1188eeffu32, 0xef9911ff] {
            let read = |name: &str| match name {
                n if n == line => Some(0x012345ff),
                n if n == dot => Some(accent),
                other => panic!("unexpected {host} colour {other}"),
            };
            let args = engine
                .placed_surface_args_with(board, generation, |_| u64::MAX, Some(host), read)
                .unwrap();
            assert_eq!(colours(&args), [0x012345ff, accent], "{host}");
            let local = |key| {
                assert_eq!(key, u32::MAX);
                0x445566ff
            };
            let overridden = engine
                .placed_surface_args_with(board, generation, local, Some(host), |name| {
                    assert_eq!(name, line, "local accent must bypass {dot}");
                    read(name)
                })
                .unwrap();
            assert_eq!(colours(&overridden), [0x012345ff, 0x445566ff], "{host}");
        }
    }
    for (dark, fallback) in [(false, 0x30b0c7ff), (true, 0x40c8e0ff)] {
        let read = |key| if key == 0 { u64::from(dark) } else { u64::MAX };
        let args = engine
            .placed_surface_args_with(board, generation, read, Some("ios"), |_| None)
            .unwrap();
        assert_eq!(colours(&args), [fallback, 0x123456ff]);
    }
}

/// Every box and the canvas beside it have the same colour, whatever changed it. A canvas alone
/// changes too, though the page around it does not.
#[test]
fn a_canvas_has_the_colour_of_its_box_in_each_mode_and_at_each_dial() {
    let design = "forma board

axes
  palette = calm | vivid
  brand = blue | green

dials
  hue: number = 295 in 0..360 step=1 runtime

theme
  board = light-dark(#fafafa, oklch(0.3 0.04 250))
    when palette=vivid: light-dark(oklch(0.9 0.1 120), #000000)
    when brand=green: #00802080
    when palette=vivid brand=green: oklch(0.6 0.15 30 / 0.5)
  ink = light-dark(oklch(0.54 0.11 hue), color-mix(in oklch, #336699, oklch(0.6 0.1 hue) 15%))
    when palette=vivid: Canvas
  Canvas = light-dark(#fefefe, #010203)
  AccentColor = light-dark(oklch(0.5 0.1 hue), #66aaff)
  host = -exact-platform-color(ios systemTealColor, web var(--ink), light-dark(#30b0c7, #40c8e0))
  hosts = #c8102e
    when palette=vivid: -exact-platform-color(macos systemRedColor, #ff383c80)
  Field = -exact-platform-color(ios secondarySystemFillColor, light-dark(#e5e5ea, #3a3a3c))
";
    let source = r##"component App:
  action more:
    setMode("palette", "vivid")
  action green:
    setMode("brand", "green")
  action turn:
    setDial("hue", 40)
  action both:
    setMode("palette", "calm")
    setDial("hue", 200)
  view:
    column:
      button "More" press=more testId="more"
      button "Green" press=green testId="green"
      button "Turn" press=turn testId="turn"
      button "Both" press=both testId="both"
      Pairs()
      column -exact-mode="palette=vivid":
        Pairs()
      canvas surface=alone(a=color("ink")) width=20 height=20

component Pairs:
  view:
    column:
      box background-color="board" width=20 height=20
      box background-color="ink" width=20 height=20
      box background-color="AccentColor" width=20 height=20
      box background-color="host" width=20 height=20
      box background-color="hosts" width=20 height=20
      box background-color="Field" width=20 height=20
      canvas surface=board(a=color("board"), b=color("ink"), c=color("AccentColor"), d=color("host"), e=color("hosts"), f=color("Field")) width=20 height=20
      text "Board" color="board"
      text "Ink" color="ink"
      text "Accent" color="AccentColor"
      text "Host" color="host"
      text "Hosts" color="hosts"
      text "Field" color="Field"
"##;
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app.contract");
    std::fs::write(&app, source).unwrap();
    std::fs::write(dir.path().join("app.forma"), design).unwrap();
    let plan = contract::compile_path(&app).unwrap();
    let links = exact_core_plan::Links {
        native: Some(&exact_core_plan::native_tables::NativeTables::UIKIT_TEST),
        ..exact_core_link::apple_development(false, true)
    };
    let mut engine: CoreEngine = CoreEngine::product(plan, 1, inputs(), links).unwrap();
    engine.open("/").unwrap();
    let mut scene = exact_scene::Snapshot::default();
    let mut seen = std::collections::BTreeSet::new();
    for press in ["", "turn", "more", "green", "both"] {
        if !press.is_empty() {
            let question = Question::Find {
                test_id: press.into(),
            };
            let Ok(Answered::Node(Some(node))) = engine.sync(question) else {
                panic!("no {press}");
            };
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
        }
        if let Some(revision) = engine.take_revision().unwrap() {
            let h = &revision.header;
            scene.apply(&revision).unwrap();
            let shown = Acknowledgement::new(h.session, h.revision, h.generation);
            assert_eq!(engine.acknowledge(shown), Verdict::Accepted);
        }
        for dark in [false, true] {
            let place = |key| if key == 0 { dark.into() } else { u64::MAX };
            let shown = engine.shown_surfaces_with(|_, _| Some([0; 4]));
            assert_eq!(shown.len(), 3);
            let drawn: Vec<_> = shown
                .iter()
                .map(|(node, generation, ..)| {
                    let args = engine.placed_surface_args(*node, *generation, place);
                    colours(&args.expect("each colour has a value"))
                })
                .collect();
            let boxes = scene.all_reading_order().into_iter().filter_map(|node| {
                let paint = scene.row::<exact_scene::Paint>(node)?.0;
                let pair = [paint.background_light, paint.background_dark];
                (pair != [0; 2]).then_some(pair[usize::from(dark)])
            });
            let boxes: Vec<_> = boxes.collect();
            assert_eq!(drawn[..2].concat(), boxes, "{press} dark={dark}");
            assert_eq!(drawn[2], [boxes[1]], "{press} dark={dark}");
            let texts = scene.all_reading_order().into_iter().filter_map(|node| {
                let (ink, _) = scene.row::<exact_scene::TextColour>(node)?;
                let (_, text) = scene.row::<exact_scene::Text>(node)?;
                let of = ["Board", "Ink", "Accent", "Host", "Hosts", "Field"]
                    .iter()
                    .position(|name| text == name)?;
                Some((of, [ink.light, ink.dark][usize::from(dark)]))
            });
            let texts: Vec<_> = texts.collect();
            assert_eq!(texts.len(), 12);
            for (at, (of, ink)) in texts.into_iter().enumerate() {
                let shown = boxes[at / 6 * 6 + of];
                assert_eq!(ink, shown, "text {at} {press} dark={dark}");
            }
            seen.insert(boxes);
        }
    }
    assert_eq!(seen.len(), 10, "each step changes a colour");
}

/// The colours among the arguments of one canvas.
fn colours(args: &[u8]) -> Vec<u32> {
    let kind = [&5u32.to_le_bytes()[..], b"color", &4u32.to_le_bytes()].concat();
    let rows = args.windows(kind.len() + 4);
    rows.filter(|w| w.starts_with(&kind))
        .map(|w| u32::from_be_bytes(*w.last_chunk().unwrap()))
        .collect()
}

#[test]
fn motion_answers_only_the_canvas_that_asked() {
    use exact_engine_api::Calls;
    let source = r#"component App:
  state shown = true
  mutation answer as shape string
  action ask:
    send answer = requestPermission("accelerometer", "world")
  action toggle:
    shown = !shown
  view:
    column:
      if shown:
        canvas surface=world() width=80 height=48 testId="game"
      button "Shake" press=ask testId="ask"
      button "Toggle" press=toggle testId="toggle"
      text (failed(answer) ? "failed" : answer ?? "waiting") testId="answer"
"#;
    for (sensor, replace, expected) in [
        (Some(true), false, "granted"),
        (Some(false), false, "unavailable"),
        (None, false, "failed"),
        (Some(true), true, "failed"),
    ] {
        let mut engine = boot_plan(contract::compile(source).unwrap());
        let game = node(&mut engine, "game");
        tap(&mut engine, "ask");
        assert!(engine.take_calls().is_empty());
        assert_eq!(engine.motion_target(), Some(Some(game)));
        if replace {
            tap(&mut engine, "toggle");
            tap(&mut engine, "toggle");
            assert_eq!(engine.motion_target(), Some(None));
        }
        assert!(engine.answer_motion(sensor));
        assert!(!engine.answer_motion(sensor));
        present(&mut engine);
        let node = node(&mut engine, "answer");
        let Ok(Answered::Texts(texts)) = engine.sync(Question::Text { node }) else {
            panic!("missing answer");
        };
        assert_eq!(texts.join(""), expected);
    }
}

#[test]
fn model_sends_follow_the_shown_canvas() {
    use exact_engine_api::Calls;
    let source = r#"component App:
  state visible = true
  mutation shown as shape bool
  mutation cleared as shape bool
  action replace:
    send cleared = unloadModel("world", "stage")
    send shown = loadModel("world", "stage", "https://example.org/next.model")
  action load(url: string):
    send shown = loadModel("world", "stage", url)
  action clear:
    send shown = unloadModel("world", "stage")
  action toggle:
    visible = !visible
  view:
    column:
      canvas surface=other() width=80 height=48
      if visible:
        canvas surface=world() width=80 height=48 testId="game"
        canvas surface=world() width=40 height=24 testId="second"
      button "Load" press=load("https://example.org/fox.model") testId="load"
      button "Clear" press=clear testId="clear"
      button "Replace" press=replace testId="replace"
      button "Toggle" press=toggle testId="toggle"
      text match failure(shown) { case some(why) => why.message, case none => (shown ?? false) ? "full" : "empty" } testId="answer"
"#;
    let mut engine = boot_plan(contract::compile(source).unwrap());
    tap(&mut engine, "load");
    assert!(engine.take_calls().is_empty());
    let read = |engine: &mut CoreEngine| {
        present(engine);
        let node = node(engine, "answer");
        let Ok(Answered::Texts(texts)) = engine.sync(Question::Text { node }) else {
            panic!("missing model answer");
        };
        texts.join("")
    };
    let game = node(&mut engine, "game");
    assert_ne!(game, node(&mut engine, "second"));
    let generation = engine.node_generation(game).unwrap();
    let load = engine.pop_model_send().unwrap();
    assert_eq!(engine.model_target(&load), Some((game, generation)));
    assert_eq!(load.place, "stage");
    assert_eq!(load.url.as_deref(), Some("https://example.org/fox.model"));
    assert!(engine.pop_model_send().is_none());
    assert_eq!(engine.answer_model(load, Ok(true)), Verdict::Accepted);
    assert_eq!(read(&mut engine), "full");

    tap(&mut engine, "clear");
    let clear = engine.pop_model_send().unwrap();
    assert_eq!(engine.model_target(&clear), Some((game, generation)));
    assert_eq!(clear.place, "stage");
    assert_eq!(clear.url, None);
    assert_eq!(engine.answer_model(clear, Ok(false)), Verdict::Accepted);
    assert_eq!(read(&mut engine), "empty");

    tap(&mut engine, "load");
    let load = engine.pop_model_send().unwrap();
    let why = "stage has no free texture layers";
    assert_eq!(
        engine.answer_model(load, Err(why.into())),
        Verdict::Accepted
    );
    assert_eq!(read(&mut engine), why);

    tap(&mut engine, "load");
    let old = engine.pop_model_send().unwrap();
    assert!(engine.model_target(&old).is_some());
    tap(&mut engine, "toggle");
    tap(&mut engine, "toggle");
    assert_eq!(engine.model_target(&old), None);
    assert_eq!(engine.answer_model(old, Ok(true)), Verdict::Accepted);
    assert!(read(&mut engine).contains("canvas `world` closed"));

    tap(&mut engine, "toggle");
    tap(&mut engine, "load");
    tap(&mut engine, "toggle");
    let missing = engine.pop_model_send().unwrap();
    assert_eq!(engine.model_target(&missing), None);
    assert_eq!(engine.answer_model(missing, Ok(true)), Verdict::Accepted);
    assert!(read(&mut engine).contains("world"));

    tap(&mut engine, "load");
    let superseded = engine.pop_model_send().unwrap();
    tap(&mut engine, "clear");
    let clear = engine.pop_model_send().unwrap();
    assert_eq!(engine.model_target(&superseded), None);
    assert_eq!(engine.answer_model(clear, Ok(false)), Verdict::Accepted);
    assert_eq!(
        engine.answer_model(superseded, Ok(true)),
        Verdict::Cancelled
    );
    assert_eq!(read(&mut engine), "empty");

    tap(&mut engine, "load");
    let pending = engine.pop_model_send().unwrap();
    tap(&mut engine, "toggle");
    assert_eq!(
        engine.answer_model(pending, Err(why.into())),
        Verdict::Accepted
    );
    let message = read(&mut engine);
    assert!(
        message.contains("world") && message.contains(why),
        "{message}"
    );
    tap(&mut engine, "toggle");

    tap(&mut engine, "replace");
    let clear = engine.pop_model_send().unwrap();
    let next = engine.pop_model_send().unwrap();
    assert_eq!(clear.url, None);
    assert_eq!(next.url.as_deref(), Some("https://example.org/next.model"));
    assert_eq!(engine.answer_model(next, Ok(true)), Verdict::Accepted);
    present(&mut engine);
    assert_eq!(engine.answer_model(clear, Ok(false)), Verdict::Accepted);
    assert_eq!(read(&mut engine), "full");
}

#[test]
fn model_replies_keep_the_clips_of_the_last_successful_load() {
    let source = r#"component App:
  mutation model as shape LoadedModel
  action open:
    send model = loadModel("world", "stage", "https://example.org/fox.model")
  action clear:
    send model = unloadModel("world", "stage")
  view:
    column:
      canvas surface=world() width=80 height=48
      button "Open" press=open testId="open"
      button "Clear" press=clear testId="clear"
      text match model { case some(m) => `${m.shown} ${m.clips.map(c => c.name).join(",")} ${m.clips.map(c => c.duration).join(",")}`, case none => "waiting" } testId="answer"
"#;
    let mut engine = boot_plan(contract::compile(source).unwrap());
    let mut change = |button, result, expected| {
        tap(&mut engine, button);
        let send = engine.pop_model_send().unwrap();
        assert_eq!(
            engine.answer_model_with_clips(send, result),
            Verdict::Accepted
        );
        present(&mut engine);
        let node = node(&mut engine, "answer");
        let Ok(Answered::Texts(texts)) = engine.sync(Question::Text { node }) else {
            panic!("missing clip list");
        };
        assert_eq!(texts.join(""), expected);
    };
    let three = vec![
        ("Left".into(), 0.5),
        ("Look up ↑".into(), 1.25),
        ("Right".into(), 2.),
    ];
    let shown = "true Left,Look up ↑,Right 0.5,1.25,2";
    change("open", Ok(Some(three)), shown);
    change("open", Err("too large".into()), shown);
    change("open", Ok(Some(vec![("Down".into(), 3.)])), "true Down 3");
    change("open", Ok(Some(vec![])), "true  ");
    change("clear", Ok(None), "false  ");
}
