use exact_schema::{ControlKind, NodeType, Paragraph, TextStyle};

/// What a product writes out instead of linking matches `exact_schema`'s initial values.
#[test]
fn the_written_initial_values_are_the_kernels() {
    let base = super::viewport::measure_style();
    assert_eq!(base, TextStyle::initial());
    assert_eq!(
        super::viewport::measure_paragraph(base),
        Paragraph::initial(base)
    );
    assert_eq!(
        Some(super::publication::UNNAMED_CONTROL),
        ControlKind::from_parts(NodeType::Control, None, None, false).map(Into::into)
    );
}

/// Each written value is compared: changed, it is not the initial value.
#[test]
fn a_changed_initial_value_is_refused() {
    let kernel = TextStyle::initial();
    let mut base = super::viewport::measure_style();
    base.font_stretch += 1.;
    assert_ne!(base, kernel);
    let mut plain = super::viewport::measure_paragraph(kernel);
    plain.line_clamp += 1;
    assert_ne!(plain, Paragraph::initial(kernel));
}

#[test]
fn engine_retire_step_releases_open_session_incrementally() {
    use exact_engine_api::{Deadlines, Engine, Metrics, StyledPlatform, Verdict, Viewport};
    struct Fixed;
    impl StyledPlatform for Fixed {
        fn measure(&self, _r: &exact_scene::text::Measurement<'_>) -> Metrics {
            Metrics {
                width: 40.,
                height: 16.,
                baseline: 12.,
            }
        }
    }
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/hello/app.contract");
    let plan = exact_plan::Plan::decode(&contract::compile_path(&path).unwrap().encode()).unwrap();
    let mut engine = super::CoreEngine::new(
        &plan,
        1,
        super::HostInputs {
            viewport: Viewport {
                width: 390.,
                height: 844.,
                font: 16.,
            },
            platform: Box::new(Fixed),
            column: exact_core_plan::StyleColumn::Web,
        },
    )
    .unwrap();
    assert_eq!(engine.live_clock(Box::new(|| 100.)), Verdict::Accepted);
    engine.open("/").unwrap();
    assert!(engine.session.is_some());
    let mut steps = 0usize;
    while !engine.retire_step() {
        steps += 1;
        assert!(steps < 10_000);
    }
    assert!(engine.session.is_none());
    assert!(engine.closed.is_none());
    assert!(engine.retire_step());
    assert_eq!(engine.live_clock(Box::new(|| 200.)), Verdict::Ended);
}

#[cfg(exact_host_appkit)]
#[test]
fn opening_follow_end_clamps_before_testing_the_measured_gap() {
    use super::failure_tests::grid_engine;
    use exact_engine_api::Engine;

    for (top, height, expected) in [
        (-1., 359.5, 0.5),
        (0., 359.5, 0.5),
        (90., 180., 90.),
        (179.5, 180., 180.),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    list listStyle="none" virtualized=true estimated-item-height=90 width=240 height={height} scrollFollowEnd=true scrollTop={top}:
      for i in range(4) key=i:
        row height=90
"#
        ))
        .unwrap();
        let mut engine = grid_engine(&plan, 1, 640.);
        engine.open("/").unwrap();
        engine.prepare_list_viewports().unwrap();
        let session = engine.session.as_ref().unwrap();
        let list = session.virtualized_list_slots()[0];
        assert_eq!(
            session.window_position(list),
            Some((expected, 360. - height))
        );
        assert!(engine.take_revision().unwrap().is_some());
    }
}

#[test]
fn a_list_populated_and_revealed_in_one_turn_publishes_the_requested_row() {
    use super::*;
    use crate::failure_tests::{Host, Op};

    let plan = contract::compile(
        r#"component App
  state count = 0
  action load
    count = 200
    scrollIntoView("feed", 199, block="end", inline="center", behavior="smooth")
  action restore
    scrollIntoView("feed", 199, offset=-7)
  view
    column
      button "Load" press=load testId="load"
      button "Restore" press=restore testId="restore"
      list id="feed" listStyle="none" virtualized=true estimated-item-height=36 width=320 height=180
        for i in range(count) key=i
          view height=36 testId=`item-${i}`
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    host.apply(&Op::Press("load"));
    assert!(host.apply(&Op::Take).starts_with("taken"));
    assert!(host.engine.take_host_commands().is_empty());
    let ack = host.last.take().unwrap();
    assert_eq!(host.engine.acknowledge(ack), Verdict::Accepted);
    let item = host.node("item-199");
    let row = host.scene.parent(item).unwrap();
    let commands = host.engine.take_acknowledged_host_commands(ack);
    if !cfg!(any(
        exact_host_appkit,
        exact_list_reveals,
        target_os = "ios"
    )) {
        assert!(commands.is_empty());
        return;
    }
    assert_eq!(
        commands,
        [HostCommand::Reveal(
            row,
            RevealPosition::Align {
                block: 2,
                inline: 1,
                smooth: true,
            }
        )]
    );

    host.apply(&Op::Press("restore"));
    assert!(host.engine.take_revision().unwrap().is_none());
    assert_eq!(
        host.engine.take_host_commands(),
        [HostCommand::Reveal(
            row,
            RevealPosition::Offset((-7f32).to_bits())
        )]
    );
}

#[cfg(any(exact_host_appkit, target_os = "ios"))]
#[test]
fn select_text_targets_the_newly_presented_field_and_then_the_unchanged_field() {
    use super::*;
    use crate::failure_tests::{Host, Op};

    let plan = contract::compile(
        r#"component App:
  state searching = false
  action find:
    searching = true
    selectText("query")
  view:
    column:
      button "Find" press=find testId="find"
      if searching:
        input id="query" testId="editor" value="Soup" aria-label="Search"
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    host.apply(&Op::Press("find"));
    host.apply(&Op::Take);
    assert!(host.engine.take_host_commands().is_empty());
    let ack = host.last.take().unwrap();
    assert_eq!(host.engine.acknowledge(ack), Verdict::Accepted);
    let selection = [HostCommand::SelectText(host.node("editor"))];
    assert_eq!(host.engine.take_acknowledged_host_commands(ack), selection);

    host.apply(&Op::Press("find"));
    assert!(host.engine.take_revision().unwrap().is_none());
    assert_eq!(host.engine.take_host_commands(), selection);
}

#[test]
fn computed_icon_names_match_literal_symbols_in_the_window_and_its_rows() {
    use super::failure_tests::{Host, Op};
    use super::*;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let write = |file: &str, contents| std::fs::write(path.join(file), contents).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"dev.test.icons","name":"Icons"},"host":{"macos":{}}}"#,
    );
    write(
        "app.forma",
        r#"forma t
theme
  ink = #000000
icons
  icon.reply = icon(sf "bubble.left")
  icon.saved = icon(sf "star.fill")
  icon.cutout = icon(svg "mark.svg")
"#,
    );
    std::fs::create_dir(path.join("assets")).unwrap();
    write(
        "assets/mark.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><path fill="currentColor" fill-rule="evenodd" d="M0 0H8V8H0Z M2 2H6V6H2Z"/></svg>"#,
    );
    write(
        "app.contract",
        r#"component App
  state name = "reply"
  action save
    name = "saved"
  view
    column
      button press=save testId="save"
        text "Save"
      image "symbol:icon.reply" testId="fixed"
      image `symbol:icon.${name}` testId="window"
      for i in range(2) key=i
        image `symbol:icon.${i == 0 ? name : "cutout"}` testId=`row:${i}`
"#,
    );
    let plan = contract::compile_path(&path.join("app.contract")).unwrap();
    assert_eq!(plan.icons.len(), 3);

    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Take);
    assert_eq!(
        host.engine.acknowledge(host.last.take().unwrap()),
        Verdict::Accepted
    );

    let check = |h: &mut Host, selected: &str| {
        let (images, _) = h.engine.image_and_vector_rows().unwrap();
        assert_eq!(images.len(), 4);
        for (slot, expected) in [
            ("fixed", "bubble.left"),
            ("window", selected),
            ("row:0", selected),
            ("row:1", "mark.svg"),
        ] {
            let id = h.node(slot);
            let image = images
                .iter()
                .find(|im| im.node == id)
                .unwrap_or_else(|| panic!("missing {slot} image"));
            assert_eq!(image.source, expected, "{slot}");
        }
    };
    check(&mut host, "bubble.left");

    let node = host.node("save");
    assert_eq!(host.engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(host.engine.run(), Verdict::Accepted);
    #[cfg(exact_canvas_images)]
    assert!(host.engine.take_revision().unwrap().is_some());
    check(&mut host, "star.fill");

    #[cfg(exact_canvas_images)]
    {
        host.engine.set_portable_symbols(true);
        let id = host.node("row:1");
        let (images, _) = host.engine.image_and_vector_rows().unwrap();
        let mark = images.iter().find(|im| im.node == id).expect("second row");
        let cutout = exact_schema::Icon::parse(&mark.source).expect("portable mark after Save");
        assert!(cutout.even_odd && !cutout.path.is_empty());
    }
}

#[cfg(any(exact_host_appkit, target_os = "ios"))]
#[test]
fn ordered_range_replacement_resolves_the_newly_mounted_editor() {
    use super::*;
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  state visible = false
  state draft = "a🌊z"
  action show:
    visible = true
    focus("note")
    setSelectionRange("note", 1, 3)
    setRangeText("note", "x", 1, 3, "end")
    setRangeText("missing", "skip")
    setRangeText("note", "backwards", 2, 1)
  view:
    column:
      button "Show" press=show testId="show"
      if visible:
        textarea id="note" testId="editor" bind=draft aria-label="Note"
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    host.apply(&Op::Press("show"));
    assert!(host.apply(&Op::Take).starts_with("taken"));
    assert!(host.engine.take_host_commands().is_empty());
    let ack = host.last.take().unwrap();
    assert_eq!(host.engine.acknowledge(ack), Verdict::Accepted);
    let id = host.node("editor");
    let expected = [
        HostCommand::Focus(id),
        HostCommand::TextRange(
            id,
            Box::new(TextRange {
                offsets: [1, 3],
                generation: host.scene.item(id).unwrap().node.generation,
                revision: host.scene.header.revision,
                mode: RangeMode::None,
            }),
        ),
        HostCommand::ReplaceText(
            id,
            Box::new(TextReplacement {
                text: "x".into(),
                range: Some([1, 3]),
                selection: ReplacementSelection::End,
            }),
        ),
    ];
    assert_eq!(host.engine.take_acknowledged_host_commands(ack), expected);
    assert!(host.engine.take_host_commands().is_empty());
}

#[test]
fn keyboard_policy_reads_the_plan_once_including_an_absent_declaration() {
    use super::{failure_tests::test_host, CoreEngine, KeyboardPolicy};
    use exact_engine_api::Viewport;
    for (decl, expected) in [
        ("", None),
        (
            " interactive-widget=\"overlays-content\"",
            Some(KeyboardPolicy::Overlay),
        ),
        (
            " interactive-widget=\"resizes-content\"",
            Some(KeyboardPolicy::ResizeContent),
        ),
        (
            " interactive-widget=\"resizes-visual\"",
            Some(KeyboardPolicy::ResizeVisual),
        ),
    ] {
        let src = format!("component App\n  view\n    main{decl} width=390 height=844\n");
        let plan = contract::compile(&src).unwrap();
        let host = test_host(Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        });
        let engine = CoreEngine::new(&plan, 7, host).unwrap();
        assert_eq!(engine.tests.policy_scans.get(), 0);
        for _ in 0..64 {
            assert_eq!(engine.keyboard_policy(), expected);
        }
        assert_eq!(engine.tests.policy_scans.get(), 1, "{decl:?}");
        #[cfg(exact_engine_development)]
        {
            use exact_engine_api::Engine;
            let mut engine = engine;
            engine.open("/").unwrap();
            let different = contract::compile(&format!("{src}      text \"extra\"\n")).unwrap();
            assert!(engine.replace_design_plan(&different.encode()).is_err());
            assert_eq!(engine.keyboard_policy(), expected);
            assert_eq!(engine.tests.policy_scans.get(), 1);
            engine.replace_design_plan(&plan.encode()).unwrap();
            assert_eq!(engine.keyboard_policy(), expected);
            assert_eq!(engine.tests.policy_scans.get(), 2);
        }
    }
}

#[cfg(all(exact_native, exact_host_appkit))]
#[test]
fn selection_only_accepts_the_current_editor_and_measured_range() {
    use super::*;
    use crate::failure_tests::{Host, Op};
    use HostCommand::{Format, RemoveAllRanges, ReplaceText, TextRange};
    let plan = contract::compile(
        r#"component App:
  state width = 0
  action report(e: InputEvent):
    width = rangeFrame("draft", e.selectionStart, e.selectionEnd).width
  action inspect:
    width = rangeFrame("draft", 1, 3).width
  action select:
    setSelectionRange("draft", 1, 3, "backward")
    setRangeText("draft", "é", 1, 3, "select")
    setRangeText("draft", "", -1, 2)
    setSelectionRange("draft", -1, 2)
    setRangeText("draft", "x", 4294967297.9, 4294967299)
    format("draft", "bold")
    format("draft", "link", "/plan")
    format("absent", "bold")
    removeAllRanges()
  view:
    column:
      input id="draft" testId="draft" value="a🌊" aria-label="Draft" selectionchange=report
      input id="other" testId="other" value="ab" aria-label="Other"
      button "Select" testId="select" press=select
      button "Inspect" testId="inspect" press=inspect
      text width
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    let node = host.node("draft");
    let target = Target {
        node,
        generation: host.scene.item(node).unwrap().node.generation,
        revision: host.scene.header.revision,
    };
    host.apply(&Op::Press("select"));
    let _ = host.apply(&Op::Take);
    let cmds = host.engine.take_host_commands();
    let [TextRange(n, a), ReplaceText(_, b), TextRange(_, selection), ReplaceText(_, replacement), Format(bold, words), Format(_, link), RemoveAllRanges] =
        &cmds[..]
    else {
        panic!("unexpected command order {cmds:?}");
    };
    assert_eq!(*n, node);
    assert_eq!(a.mode, RangeMode::Backward);
    assert_eq!(a.offsets, [1, 3]);
    assert_eq!(a.generation, target.generation);
    assert_eq!(a.revision, target.revision);
    assert_eq!(b.text, "é");
    assert_eq!(selection.offsets, [u32::MAX, 2]);
    assert_eq!(replacement.range, Some([1, 3]));
    assert_eq!(
        (*bold, words[0].as_str(), words[1].as_str()),
        (node, "bold", "")
    );
    assert_eq!(link[..], ["link", "/plan"]);
    let change = "change 4 2 12 18 3 20 8 18";
    let send = |host: &mut Host, target, request, sample: &str| {
        let event = Event::Native {
            target,
            kind: exact_scene::NativeEvent::SelectionChange,
            request,
            value: format!("1 3 backward {sample}\na🌊"),
        };
        assert_eq!(host.engine.post(event), Verdict::Queued);
        host.engine.run()
    };
    assert_eq!(
        send(
            &mut host,
            Target {
                generation: target.generation + 1,
                ..target
            },
            1,
            change,
        ),
        Verdict::Dropped
    );
    assert_eq!(send(&mut host, target, 3, change), Verdict::Accepted);
    let width = |host: &Host| {
        host.engine
            .session
            .as_ref()
            .unwrap()
            .slot_by_name("width")
            .cloned()
    };
    assert_eq!(width(&host), Some(exact_plan::Value::Number(13.)));
    assert_eq!(send(&mut host, target, 2, change), Verdict::Dropped);
    // An unfocused field reports saved offsets without any glyphs.
    let other = host.node("other");
    let saved = Event::Native {
        target: Target::new(
            target.revision,
            other,
            host.scene.item(other).unwrap().node.generation,
        ),
        kind: exact_scene::NativeEvent::SelectionChange,
        request: 4,
        value: "0 1 forward change\nab".into(),
    };
    assert_eq!(host.engine.post(saved), Verdict::Queued);
    assert_eq!(host.engine.run(), Verdict::Accepted);
    assert_eq!(host.apply(&Op::Press("inspect")), "(Queued, Accepted)");
    assert_eq!(width(&host), Some(exact_plan::Value::Number(13.)));
    host.apply(&Op::Present);
    // The selection still names the same text, but the rectangles belong to the old scene.
    assert!(host.scene.header.revision > target.revision);
    assert_eq!(
        send(&mut host, target, 5, "change 4 2 50 18"),
        Verdict::Accepted
    );
    assert_eq!(width(&host), Some(exact_plan::Value::Number(0.)));
    host.apply(&Op::Present);
    let live = Target {
        revision: host.scene.header.revision,
        ..target
    };
    assert_eq!(
        send(&mut host, live, 6, "measure 4 2 12 18 3 20 8 18"),
        Verdict::Accepted
    );
    assert_eq!(width(&host), Some(exact_plan::Value::Number(0.)));
    assert_eq!(host.apply(&Op::Press("inspect")), "(Queued, Accepted)");
    assert_eq!(width(&host), Some(exact_plan::Value::Number(13.)));
}

#[cfg(all(exact_native, exact_host_appkit))]
#[test]
fn selection_replacement_publishes_the_final_input_once() {
    use super::*;
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  state count = 0
  state draft = ""
  action edit(value: string, e: InputEvent):
    if e.inputType == "insertReplacementText" && e.selectionStart == 1 && e.selectionEnd == 3:
      count = count + 1
    if value == e.value:
      draft = value
  view:
    textarea id="draft" testId="draft" value=draft aria-label="Draft" input=edit
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    let node = host.node("draft");
    let target = Target {
        node,
        generation: host.scene.item(node).unwrap().node.generation,
        revision: host.scene.header.revision,
    };
    let send = |host: &mut Host, value: &str| {
        let event = Event::Native {
            target,
            kind: exact_scene::NativeEvent::RangeReplacement,
            request: 1,
            value: value.into(),
        };
        assert_eq!(host.engine.post(event), Verdict::Queued);
        host.engine.run()
    };
    assert_eq!(
        send(&mut host, "1\n🌊1 3 none measure\na🌊"),
        Verdict::AppRefused
    );
    let record = "4\n🌊1 3 none measure\na🌊";
    assert_eq!(send(&mut host, record), Verdict::Accepted);
    assert_eq!(send(&mut host, record), Verdict::Dropped);
    let session = host.engine.session.as_ref().unwrap();
    assert_eq!(
        session.slot(exact_plan::SlotsId(0)),
        Some(&exact_plan::Value::Number(1.))
    );
    assert_eq!(
        session.slot(exact_plan::SlotsId(1)),
        Some(&exact_plan::Value::str("a🌊"))
    );
    // TextKit reports undo through the ordinary text path to the same input handler.
    host.apply(&Op::Present);
    assert_eq!(
        host.apply(&Op::Type("draft", "".into())),
        "(Queued, Accepted)"
    );
    let session = host.engine.session.as_ref().unwrap();
    assert_eq!(
        session.slot(exact_plan::SlotsId(1)),
        Some(&exact_plan::Value::str(""))
    );
}

#[cfg(all(exact_native, exact_host_appkit, exact_selection_events))]
#[test]
fn multiline_edits_follow_the_mount_across_scene_changes() {
    use super::*;
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  state draft = ""
  state seen = ""
  state locked = false
  action edit(value: string, e: InputEvent):
    if value != "no":
      draft = value
    let data = match e.data { case some(s) => s, case none => "-" }
    seen = seen + `${e.inputType}[${data}]${e.selectionStart}-${e.selectionEnd};`
  action moved(e: InputEvent):
    seen = seen + `move[${e.value}]${e.selectionStart}-${e.selectionEnd};`
  action lock:
    locked = true
  view:
    column:
      textarea testId="draft" value=draft input=edit selectionchange=moved readonly=locked aria-label="Draft"
      input testId="password" type="password" input=edit aria-label="Secret"
      button "Lock" press=lock testId="lock"
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    let target = |host: &mut Host, name: &str| {
        let node = host.node(name);
        Target {
            node,
            generation: host.scene.item(node).unwrap().node.generation,
            revision: host.scene.header.revision,
        }
    };
    let draft = target(&mut host, "draft");
    let password = target(&mut host, "password");
    let send = |host: &mut Host, target, value: &str| {
        let event = Event::Native {
            target,
            kind: exact_scene::NativeEvent::RangeReplacement,
            request: 0,
            value: value.into(),
        };
        assert_eq!(host.engine.post(event), Verdict::Queued);
        host.engine.run()
    };
    let first = "insertFromPaste\n4\n🌊2 2 none measure\n🌊";
    assert_eq!(send(&mut host, password, first), Verdict::Dropped);
    let mut retired = draft;
    retired.generation += 1;
    assert_eq!(send(&mut host, retired, first), Verdict::Dropped);
    let mut future = draft;
    future.revision += 1;
    assert_eq!(send(&mut host, future, first), Verdict::Dropped);
    for bad in [
        "\n1\na1 1 none measure\na",
        "insertText\n4\n🌊1 1 none measure\n🌊",
    ] {
        assert_eq!(send(&mut host, draft, bad), Verdict::AppRefused);
    }
    assert_eq!(send(&mut host, draft, first), Verdict::Accepted);
    host.apply(&Op::Present);
    assert!(host.scene.header.revision > draft.revision);
    let deletion = "deleteContentBackward\n0\n0 0 none measure\n";
    assert_eq!(send(&mut host, draft, deletion), Verdict::Accepted);
    host.apply(&Op::Present);
    let refused = "insertText\n2\nno2 2 none measure\nno";
    assert_eq!(send(&mut host, draft, refused), Verdict::Accepted);
    host.apply(&Op::Present);
    assert_eq!(host.apply(&Op::Press("lock")), "(Queued, Accepted)");
    assert_eq!(send(&mut host, draft, first), Verdict::Dropped);
    let session = host.engine.session.as_ref().unwrap();
    assert_eq!(
        session.slot(exact_plan::SlotsId(0)),
        Some(&exact_plan::Value::str(""))
    );
    assert_eq!(
        session.slot(exact_plan::SlotsId(1)),
        Some(&exact_plan::Value::str(
            "insertFromPaste[🌊]2-2;move[🌊]2-2;deleteContentBackward[-]0-0;move[]0-0;insertText[no]2-2;"
        ))
    );
}

/// The replacement can be sent before the lock reaches the screen.
#[cfg(all(exact_native, exact_host_appkit))]
#[test]
fn a_replacement_for_a_field_that_became_read_only_is_dropped() {
    use super::*;
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  state draft = "kept"
  state locked = false
  action edit(value: string):
    draft = value
  action lock:
    locked = true
  view:
    column:
      input testId="draft" value=draft readonly=locked input=edit aria-label="Draft"
      button "Lock" press=lock testId="lock"
"#,
    )
    .unwrap();
    for (lock, verdict, draft) in [
        (false, Verdict::Accepted, "late"),
        (true, Verdict::Dropped, "kept"),
    ] {
        let mut host = Host::new(&plan);
        host.engine.open("/").unwrap();
        host.apply(&Op::Present);
        let node = host.node("draft");
        let target = Target {
            node,
            generation: host.scene.item(node).unwrap().node.generation,
            revision: host.scene.header.revision,
        };
        if lock {
            assert_eq!(host.apply(&Op::Press("lock")), "(Queued, Accepted)");
        }
        let event = Event::Native {
            target,
            kind: exact_scene::NativeEvent::RangeReplacement,
            request: 1,
            value: "4\nkept1 3 none measure\nlate".into(),
        };
        assert_eq!(host.engine.post(event), Verdict::Queued);
        assert_eq!(host.engine.run(), verdict);
        let session = host.engine.session.as_ref().unwrap();
        assert_eq!(
            session.slot(exact_plan::SlotsId(0)),
            Some(&exact_plan::Value::str(draft))
        );
    }
}

#[cfg(all(exact_native, exact_host_appkit))]
#[test]
fn change_only_text_uses_the_commit_handlers_arity() {
    use super::*;
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  state visits = ""
  action scalar(value: string):
    visits = visits + value
  action commit(value: string, e: InputEvent):
    match e.data:
      some(data):
        visits = "unexpected replacement"
      none:
        if value == e.value && e.inputType == "" && e.selectionStart == 0 && e.selectionEnd == 0 && e.selectionDirection == "none" && !e.checked && !e.cancelable && !e.isComposing:
          visits = visits + value
  view:
    column:
      input testId="scalar" change=scalar aria-label="Scalar"
      input testId="record" change=commit aria-label="Record"
      text visits
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    for field in ["scalar", "record"] {
        host.apply(&Op::Present);
        assert_eq!(
            host.apply(&Op::Type(field, field.into())),
            "(Queued, Accepted)",
            "{field}"
        );
    }
    let session = host.engine.session.as_ref().unwrap();
    assert_eq!(
        session.slot(exact_plan::SlotsId(0)),
        Some(&exact_plan::Value::str("scalarrecord"))
    );
}

/// A collapsing title repeats its report with the entire stack still mounted.
#[cfg(not(exact_native))]
#[test]
fn controller_reports_read_only_their_own_visit() {
    use super::failure_tests::{Host, Op};
    use exact_engine_api::{ContentOwnerId, Engine, OwnerSample, SafeAreaInsets, Verdict};

    let plan = contract::compile(
        r#"
routes nav
  home "/"
    item "/i/:id"
  notfound
component App
  state n = 0
  action deeper
    let next = n + 1
    n = next
    nav = push(nav, path("item", `${next}`))
  action back
    nav = back(nav)
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}` position="absolute" inset=0
          button press=deeper testId="deeper"
            text "Deeper"
"#,
    )
    .unwrap();
    let mut h = Host::new(&plan);
    h.engine.open("/").unwrap();
    for depth in 1..=64 {
        if depth > 1 {
            assert!(h.apply(&Op::Press("deeper")).contains("Accepted"));
        }
        while h.apply(&Op::Present).starts_with("taken") {}
        if ![1, 8, 64].contains(&depth) {
            continue;
        }
        let entries = h.scene.entries();
        assert_eq!(entries.len(), depth);
        let node = entries.last().unwrap().0.node;
        let id = ContentOwnerId {
            node,
            generation: h.scene.item(node).unwrap().node.generation,
        };
        for top in [106., 98., 98.] {
            let sample = OwnerSample {
                width: 320.,
                height: 640.,
                safe_area: SafeAreaInsets {
                    top,
                    ..Default::default()
                },
                cover: 0,
            };
            let before = h.engine.tests.entries_read.get();
            let result = h.engine.update_controller(id, sample, None, [16., 16.]);
            assert!(matches!(result, Verdict::Accepted | Verdict::Idle));
            let read = h.engine.tests.entries_read.get() - before;
            assert_eq!(read, 1, "{depth} visits, top {top}");
            while h.apply(&Op::Present).starts_with("taken") {}
        }
        // Withdraw the projection as a design replacement does. This
        // forces the scan and proves the counter catches it.
        let held = h.engine.view.last.take().unwrap();
        let reads = &h.engine.tests.entries_read;
        let before = reads.get();
        assert_eq!(h.engine.view.owner_modal_route(&h.scene, node, reads), None);
        assert_eq!(reads.get() - before, depth as u64);
        h.engine.view.last = Some(held);
    }
}

#[test]
fn world_canvas_sites_are_independent_of_accessible_names() {
    use crate::failure_tests::{Host, Op};
    use exact_engine_api::Engine;

    let plan = contract::compile(
        r#"component App
  view
    column
      canvas surface=world() aria-label="Five dice" width=100 height=100
      for i in range(2) key=i
        canvas surface=other() aria-label="world" width=100 height=100
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    let children = &host.scene.item(host.scene.roots()[0]).unwrap().children;
    let [first, second, third] = children[..] else {
        panic!("expected three canvases, found {children:?}")
    };
    for (node, label, name) in [
        (first, "Five dice", "world"),
        (second, "world", "other"),
        (third, "world", "other"),
    ] {
        assert_eq!(host.scene.name(node).as_deref(), Some(label));
        let site = host
            .scene
            .row::<exact_scene::Site>(node)
            .expect("canvas site")
            .0
            .site;
        let surface = plan.node(exact_plan::NodesId(site)).surface.unwrap();
        assert_eq!(plan.str(plan.surface(surface).name), name);
    }
}

#[test]
fn sheet_opener_follows_the_control_through_a_list_window() {
    use super::*;
    use crate::failure_tests::{Host, Op};

    let plan = contract::compile(
        r#"component App:
  state count = 200
  action remove:
    count = 0
  view:
    column:
      button "Remove" press=remove testId="remove"
      list listStyle="none" virtualized=true estimated-item-height=48 width=320 height=160:
        for i in range(4) key=i:
          row height=48:
            button "Details"
            button "Details"
      text "Answers" id="answers-title" role="heading" aria-level=2 testId="heading"
      list aria-labelledby="answers-title" virtualized=true listStyle="none" estimated-item-height=48 width=320 height=160 testId="feed":
        for i in range(count) key=i:
          row height=48:
            button "Details"
            button "Details" testId=`open-${i}`
"#,
    ).unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    let button = host.node("open-1");
    let generation = host.scene.item(button).unwrap().node.generation;
    let original = Target::new(host.scene.header.revision, button, generation);
    let anchor = host.engine.list_anchor(original).unwrap();
    assert_eq!(
        host.engine.resolve_list_anchor(&anchor),
        Some(ListDestination::Control(original))
    );
    host.apply(&Op::Scroll("feed"));
    host.apply(&Op::Present);
    let list = host.node("feed");
    let Some(ListDestination::Reveal(owner, top)) = host.engine.resolve_list_anchor(&anchor) else {
        panic!("the original item still has a position in the list");
    };
    assert_eq!((owner.node, top), (list, 48.));
    host.engine.post(Event::Scroll {
        node: list,
        motion: ScrollMotion::Start,
        position: None,
    });
    host.engine.run();
    host.apply(&Op::Present);
    let current = host.node("open-1");
    let remount = Target::new(
        host.scene.header.revision,
        current,
        host.scene.item(current).unwrap().node.generation,
    );
    assert_ne!((button, generation), (current, remount.generation));
    assert_eq!(
        host.engine.resolve_list_anchor(&anchor),
        Some(ListDestination::Control(remount))
    );
    assert!(host.engine.list_anchor(original).is_none());
    let node = host.node("remove");
    assert_eq!(host.engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(
        host.engine.resolve_list_anchor(&anchor),
        Some(ListDestination::Pending)
    );
    assert_eq!(host.engine.run(), Verdict::Accepted);
    assert_eq!(
        host.engine.resolve_list_anchor(&anchor),
        Some(ListDestination::Pending)
    );
    host.apply(&Op::Take);
    host.apply(&Op::StaleReceipt);
    assert!(host.engine.resolve_list_anchor(&anchor).is_none());
    host.apply(&Op::Present);
    let heading = host.node("heading");
    let target = Target::new(
        host.scene.header.revision,
        heading,
        host.scene.item(heading).unwrap().node.generation,
    );
    assert_eq!(
        host.engine.resolve_list_anchor(&anchor),
        Some(ListDestination::Heading(target))
    );
}

#[test]
fn sheet_return_requires_deletion_and_one_current_naming_heading() {
    use super::*;
    use crate::failure_tests::{Host, Op};

    let plan = contract::compile(
        r#"component App:
  state title = "old"
  state details = true
  state answers: string[] = ["first", "second"]
  action hide:
    details = false
  action remove:
    title = "current"
    answers = ["first"]
  action name(value: string):
    title = value
  view:
    column:
      input value=title input=name aria-label="Heading ID" testId="name"
      button "Hide" press=hide testId="hide"
      button "Remove" press=remove testId="remove"
      text "Covered" id="old" role="heading" display="none"
      text "Old" id="old" role="heading" testId="old-heading"
      text "Hidden" id="current" role="heading" aria-hidden=true
      text "Answers" id="current" role="heading" aria-level=2 testId="heading"
      text "Answers" id="caption"
      column aria-hidden=true:
        text "Hidden" id="hidden" role="heading"
      text "First" id="duplicate" role="heading"
      text "Second" id="duplicate" role="heading"
      list aria-labelledby=title virtualized=true estimated-item-height=48 height=160:
        for id in answers key=id:
          row height=48:
            text id
            if details:
              button "Details" testId=id
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    let mut opener = |id| {
        let node = host.node(id);
        let generation = host.scene.item(node).unwrap().node.generation;
        host.engine
            .list_anchor(Target::new(host.scene.header.revision, node, generation))
            .unwrap()
    };
    let first = opener("first");
    let second = opener("second");
    host.apply(&Op::Press("hide"));
    host.apply(&Op::Present);
    assert!(host.engine.resolve_list_anchor(&second).is_none());
    host.apply(&Op::Press("remove"));
    host.apply(&Op::Present);
    assert!(host.engine.resolve_list_anchor(&first).is_none());
    let heading = |host: &Host| match host.engine.resolve_list_anchor(&second) {
        Some(ListDestination::Heading(target)) => target.node,
        other => panic!("expected the visible naming heading, got {other:?}"),
    };
    assert_eq!(heading(&host), host.node("heading"));
    for id in [
        "",
        "missing",
        "old current",
        "caption",
        "duplicate",
        "hidden",
    ] {
        host.apply(&Op::Type("name", id.into()));
        host.apply(&Op::Present);
        assert!(host.engine.resolve_list_anchor(&second).is_none(), "{id}");
    }
    host.apply(&Op::Type("name", " old ".into()));
    host.apply(&Op::Present);
    assert_eq!(heading(&host), host.node("old-heading"));
}
