use super::*;
use exact_core_engine::CoreEngine;
use exact_scene::Target;

const EDITOR: &str = r#"component App:
  state draft = "B🌊c"
  state report = ""
  action edit(v: string):
    draft = v
  action moved(e: InputEvent):
    report = `${e.value} ${e.selectionStart} ${e.selectionEnd} ${e.selectionDirection}`
  action mark(label: string):
    report = label
  view:
    column:
      textarea aria-label="Notes" value=draft input=edit selectionchange=moved
      textarea aria-label="Other" value=draft input=edit
      text report
      textarea aria-label="Summary" value=draft input=edit selectionchange=mark("moved")
"#;

fn open(source: &str) -> Result<CoreEngine, String> {
    let plan = contract::compile(source).unwrap();
    let mut inputs = host(VIEWPORT);
    inputs.column = if cfg!(exact_host_appkit) {
        exact_core_plan::StyleColumn::Mac
    } else {
        exact_core_plan::StyleColumn::Ios
    };
    let mut links = exact_core_link::dynamic(inputs.column);
    // The metric column alone does not select UIKit on an Android host.
    if !cfg!(exact_host_appkit) {
        links.native = Some(&exact_core_plan::native_tables::NativeTables::UIKIT_TEST);
    }
    let mut engine = CoreEngine::selected(&plan, 1, inputs, links)?;
    engine.open("/").unwrap();
    Ok(engine)
}

#[test]
fn android_admits_the_selection_of_a_text_and_not_of_a_field() {
    use exact_core_plan::{AdmissionHost, StyleColumn};

    let plan = contract::compile(EDITOR).unwrap();
    for column in [StyleColumn::Web, StyleColumn::Ios] {
        let report = exact_core_link::dynamic(column)
            .admit_on(AdmissionHost::AndroidCanvas, &plan, |_, _| {})
            .unwrap();
        assert_eq!(
            report.missing.get("handlers.selectionchange-target"),
            Some(&2)
        );
    }
}

fn show(engine: &mut impl Engine, scene: &mut Snapshot) {
    let ack = received(engine, scene);
    assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
}

fn target(scene: &Snapshot, node: u32) -> Target {
    Target::new(
        scene.header.revision,
        node,
        scene.item(node).unwrap().node.generation,
    )
}

fn select(
    engine: &mut impl Engine,
    target: Target,
    revision: u64,
    start: u32,
    end: u32,
) -> Verdict {
    let event = Event::Native {
        target,
        kind: exact_scene::NativeEvent::SelectionChange,
        request: revision,
        value: format!("{start} {end} none change\nB🌊c"),
    };
    assert_eq!(engine.post(event), Verdict::Queued);
    engine.run()
}

#[test]
fn field_selection_reports_source_offsets_only_to_its_editor() {
    check_selection(EDITOR);
    check_selection(&EDITOR.replace("textarea", "input"));
}

fn check_selection(source: &str) {
    let mut engine = open(source).unwrap();
    let mut scene = Snapshot::default();
    show(&mut engine, &mut scene);
    let kids = &scene.item(scene.tables().roots[0]).unwrap().children;
    let (field, other, result, summary) = (kids[0], kids[1], kids[2], kids[3]);
    let listens = |node| {
        scene
            .row::<exact_scene::FieldHints>(node)
            .unwrap()
            .0
            .editor_events
    };
    assert_eq!((listens(field), listens(other)), (1, 0));
    for (revision, node, start, end, expected) in [
        (1, field, 1, 3, "B🌊c 1 3 none"),
        (2, field, 4, 4, "B🌊c 4 4 none"),
        (3, summary, 1, 3, "moved"),
    ] {
        let target = target(&scene, node);
        assert_eq!(
            select(&mut engine, target, revision, start, end),
            Verdict::Accepted
        );
        show(&mut engine, &mut scene);
        assert_eq!(scene.row::<Text>(result).unwrap().1, expected);
        assert_eq!(scene.row::<Text>(field).unwrap().1, "B🌊c");
    }
}

fn shown_editor() -> (CoreEngine, Snapshot, Target) {
    let mut engine = open(EDITOR).unwrap();
    let mut scene = Snapshot::default();
    show(&mut engine, &mut scene);
    let field = scene.item(scene.tables().roots[0]).unwrap().children[0];
    let field = target(&scene, field);
    (engine, scene, field)
}

#[test]
fn a_caret_that_a_newer_scene_overtakes_still_reaches_the_app() {
    let (mut engine, mut scene, target) = shown_editor();
    let report = scene.item(scene.tables().roots[0]).unwrap().children[2];
    assert_eq!(select(&mut engine, target, 1, 1, 1), Verdict::Accepted);
    show(&mut engine, &mut scene);
    assert!(scene.header.revision > target.revision);
    assert_eq!(scene.row::<Text>(report).unwrap().1, "B🌊c 1 1 none");
    assert_eq!(select(&mut engine, target, 2, 3, 3), Verdict::Accepted);
    show(&mut engine, &mut scene);
    assert_eq!(scene.row::<Text>(report).unwrap().1, "B🌊c 3 3 none");
    let event = Event::Native {
        target,
        kind: exact_scene::NativeEvent::RangeReplacement,
        request: 3,
        value: "1\nx4 4 none measure\nB🌊xc".into(),
    };
    assert_eq!(engine.post(event), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Dropped);
    assert!(engine.take_revision().unwrap().is_none());
}

#[test]
fn an_overtaken_caret_never_moves_into_text_that_replaced_its_own() {
    for value in ["", "B🌊d"] {
        let (mut engine, mut scene, target) = shown_editor();
        let edit = Event::Text {
            node: target.node,
            text: value.into(),
        };
        assert_eq!(engine.post(edit), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        show(&mut engine, &mut scene);
        assert_eq!(
            engine.slot_by_name("draft"),
            Some(&exact_plan::Value::str(value))
        );
        assert_eq!(select(&mut engine, target, 1, 3, 3), Verdict::Dropped);
        assert!(engine.take_revision().unwrap().is_none());
        assert_eq!(
            engine.slot_by_name("report"),
            Some(&exact_plan::Value::str(""))
        );
    }
}

#[test]
fn an_overtaken_caret_in_a_password_field_is_dropped() {
    let source = r#"component App:
  state moves = 0
  action moved:
    moves = moves + 1
  view:
    column:
      input type="password" value="" aria-label="Password" selectionchange=moved
      text `${moves}`
"#;
    let mut engine = open(source).unwrap();
    let mut scene = Snapshot::default();
    show(&mut engine, &mut scene);
    let field = scene.item(scene.tables().roots[0]).unwrap().children[0];
    let target = target(&scene, field);
    for (request, expected) in [(1, Verdict::Accepted), (2, Verdict::Dropped)] {
        let event = Event::Native {
            target,
            kind: exact_scene::NativeEvent::SelectionChange,
            request,
            value: "0 0 none change\n".into(),
        };
        assert_eq!(engine.post(event), Verdict::Queued);
        assert_eq!(engine.run(), expected);
        if expected == Verdict::Accepted {
            show(&mut engine, &mut scene);
            assert!(scene.header.revision > target.revision);
        }
    }
}

#[test]
fn malformed_or_stale_selection_produces_no_revision() {
    let (mut engine, scene, field) = shown_editor();
    let node = scene.item(scene.tables().roots[0]).unwrap().children[1];
    let other = target(&scene, node);
    let mut stale = field;
    stale.generation += 1;
    for (start, end) in [(3, 1), (1, 5), (2, 3), (0, 2)] {
        assert_eq!(
            select(&mut engine, field, 1, start, end),
            Verdict::AppRefused
        );
        assert!(engine.take_revision().unwrap().is_none());
    }
    for revision in [0, scene.header.revision + 1] {
        let mut invalid = field;
        invalid.revision = revision;
        assert_eq!(select(&mut engine, invalid, 1, 1, 3), Verdict::Dropped);
        assert!(engine.take_revision().unwrap().is_none());
    }
    let unobserved = if cfg!(exact_host_appkit) {
        Verdict::Accepted
    } else {
        Verdict::Dropped
    };
    for (t, revision, expected) in [
        (stale, 1, Verdict::Dropped),
        (other, 1, unobserved),
        (field, 0, Verdict::Dropped),
    ] {
        assert_eq!(select(&mut engine, t, revision, 1, 3), expected);
        assert!(engine.take_revision().unwrap().is_none());
    }
}

#[test]
#[cfg(not(exact_host_appkit))]
fn uikit_refuses_selection_on_an_unselectable_label() {
    let reader = r#"component App:
  state changed = false
  action moved(e: Selection):
    changed = true
  view:
    text "Rain" selectionchange=moved
"#;
    for text in [r#"text "Rain""#, r#"text "Rain" user-select="none""#] {
        let err = open(&reader.replace(r#"text "Rain""#, text))
            .err()
            .expect("unsupported target admitted");
        assert!(err.contains("handlers.selectionchange-target"), "{err}");
    }
}

#[cfg(not(exact_host_appkit))]
fn editor(scene: &Snapshot) -> Target {
    target(scene, scene.tables().roots[0])
}

#[test]
#[cfg(not(exact_host_appkit))]
fn composition_preserves_the_marked_edit_and_masks_both_turns() {
    use exact_engine_api::ShownInputs;
    use exact_scene::NativeEvent::{CompositionEnd, MarkedInput};
    let mut engine = open(
        r#"component App:
  state draft = ""
  state result = ""
  action edit(value: string, e: InputEvent):
    draft = e.isComposing ? value : "ordinary"
  action finish(value: string, e: CompositionEvent):
    result = value + "|" + e.data
  view:
    input value=draft input=edit compositionend=finish aria-label="Word"
"#,
    )
    .unwrap();
    let mut scene = Snapshot::default();
    show(&mut engine, &mut scene);
    let shown = engine.shown_identity();
    let target = editor(&scene);
    let bad = Event::Native {
        target,
        kind: MarkedInput,
        request: 2,
        value: "誤".into(),
    };
    assert_eq!(
        engine.post_shown(shown, target.revision, target.generation, bad),
        Verdict::AppRefused
    );
    for (kind, request, value, slot, expected) in [
        (MarkedInput, 1, "前かな", "draft", "前かな"),
        (CompositionEnd, 13, "仮名前仮名", "result", "前仮名|仮名"),
        (CompositionEnd, 0, "前", "result", "前|"),
    ] {
        let target = editor(&scene);
        let event = Event::Native {
            target,
            kind,
            request,
            value: value.into(),
        };
        assert_eq!(
            engine.post_shown(shown, target.revision, target.generation, event),
            Verdict::Queued
        );
        assert_eq!(engine.field_edit_queued(target), kind == MarkedInput);
        assert_eq!(engine.run(), Verdict::Accepted);
        assert_eq!(
            engine.slot_by_name(slot),
            Some(&exact_plan::Value::str(expected))
        );
        let turn = engine.latest_turn().unwrap();
        let exact_engine_api::Cause::Event(Event::Native {
            value: recorded, ..
        }) = &turn.cause
        else {
            panic!("missing native turn")
        };
        assert_eq!(recorded, if request == 0 { value } else { "" });
        assert_eq!(turn.writes.len(), 1);
        assert_eq!(
            turn.writes[0].value,
            format!("{:?}", if request == 0 { expected } else { "•••" })
        );
        if kind == MarkedInput {
            show(&mut engine, &mut scene);
        }
    }
}

#[test]
#[cfg(not(exact_host_appkit))]
fn composition_only_reader_gets_the_whole_value() {
    use exact_scene::NativeEvent::CompositionEnd;
    let mut engine = open(
        r#"component App:
  state draft = ""
  action finish(value: string):
    draft = value
  view:
    input value=draft compositionend=finish aria-label="Word"
"#,
    )
    .unwrap();
    let mut scene = Snapshot::default();
    show(&mut engine, &mut scene);
    let target = editor(&scene);
    for (request, expected) in [
        (2, Verdict::AppRefused),
        (u64::MAX, Verdict::AppRefused),
        (6, Verdict::Accepted),
    ] {
        let event = Event::Native {
            target,
            kind: CompositionEnd,
            request,
            value: "字文字".into(),
        };
        assert_eq!(engine.post(event), Verdict::Queued);
        assert_eq!(engine.run(), expected);
    }
    assert_eq!(
        engine.slot_by_name("draft"),
        Some(&exact_plan::Value::str("文字"))
    );
}

#[test]
#[cfg(exact_android_canvas)]
fn android_starts_and_ends_a_composition() {
    use exact_scene::NativeEvent::{CompositionEnd, CompositionStart};
    let source = r#"component App:
  state locked = false
  state heard = ""
  action begin(value: string, e: CompositionEvent):
    locked = true
    heard = "start " + value + "|" + e.data
  action finish(value: string, e: CompositionEvent):
    heard = "end " + value + "|" + e.data
  view:
    input disabled=locked compositionstart=begin compositionend=finish aria-label="Word"
"#;
    let run = |engine: &mut CoreEngine, scene: &Snapshot, kind, request, value: &str| {
        engine.post(Event::Native {
            target: editor(scene),
            kind,
            request,
            value: value.into(),
        });
        engine.run()
    };
    let open = |source: &str| {
        let plan = contract::compile(source).unwrap();
        let mut inputs = host(VIEWPORT);
        inputs.column = exact_core_plan::StyleColumn::Web;
        let links = exact_core_link::dynamic(inputs.column);
        let mut engine = CoreEngine::selected(&plan, 1, inputs, links).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        show(&mut engine, &mut scene);
        (engine, scene)
    };
    let heard = |engine: &CoreEngine| engine.slot_by_name("heard").cloned();

    let (mut engine, mut scene) = open(source);
    assert_eq!(
        run(&mut engine, &scene, CompositionStart, 6, "字前字"),
        Verdict::Accepted
    );
    assert_eq!(
        heard(&engine),
        Some(exact_plan::Value::str("start 前字|字"))
    );
    // The start disabled the field, and the app still hears the end.
    show(&mut engine, &mut scene);
    assert_eq!(
        run(&mut engine, &scene, CompositionEnd, 6, "仮前仮"),
        Verdict::Accepted
    );
    assert_eq!(heard(&engine), Some(exact_plan::Value::str("end 前仮|仮")));

    let alone = source
        .replace("locked = false", "locked = true")
        .replace(" compositionstart=begin", "");
    let (mut engine, scene) = open(&alone);
    run(&mut engine, &scene, CompositionEnd, 0, "前");
    assert_eq!(heard(&engine), Some(exact_plan::Value::str("")));
}

/// UIKit posts the selection of an edit and then its text.
#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
#[test]
fn an_edit_reports_the_selection_that_the_host_posted_with_it() {
    let source = EDITOR
        .replace(
            "action edit(v: string):",
            "action edit(v: string, e: InputEvent):",
        )
        .replace(
            "    draft = v\n",
            "    draft = v\n    report = `${e.selectionStart} ${e.selectionEnd}`\n",
        );
    let mut engine = open(&source).unwrap();
    let mut scene = Snapshot::default();
    show(&mut engine, &mut scene);
    let field = scene.item(scene.tables().roots[0]).unwrap().children[1];
    let hints = scene.row::<exact_scene::FieldHints>(field).unwrap().0;
    assert_eq!(hints.editor_events, 1 << 16);
    for (sent, text, expected) in [
        (Some("2 2"), "A猫B", "2 2"),
        (Some("3 3"), "A🍑B", "3 3"),
        (Some("0 0"), "B", "0 0"),
        (Some("2 3"), "Bx🌊c", "2 3"),
        (Some("1 1"), "x🌊c", "1 1"),
        // The selection belongs to one edit.
        (None, "🌊c", "0 0"),
    ] {
        let target = target(&scene, field);
        let selection = sent.map(|value| Event::Native {
            target,
            kind: exact_scene::NativeEvent::SelectionChange,
            request: 0,
            value: value.into(),
        });
        let text = Event::Text {
            node: target.node,
            text: text.into(),
        };
        for event in selection.into_iter().chain([text]) {
            assert_eq!(engine.post(event), Verdict::Queued);
        }
        while engine.run() == Verdict::Accepted {}
        show(&mut engine, &mut scene);
        assert_eq!(
            engine.slot_by_name("report"),
            Some(&exact_plan::Value::str(expected))
        );
    }
}

#[test]
fn paragraph_selection_reports_the_occurrence_and_clears() {
    let mut engine = open(
        r#"component App:
  state report = ""
  action capture(e: Selection):
    report = `${e.start}:${e.end}:${e.rects.length}:${e.text}`
  view:
    column:
      text "生と生🌊" user-select="text" selectionchange=capture
      text report
"#,
    )
    .unwrap();
    let mut scene = Snapshot::default();
    show(&mut engine, &mut scene);
    let kids = &scene.item(scene.tables().roots[0]).unwrap().children;
    let (reader, result) = (kids[0], kids[1]);
    #[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
    assert_eq!(scene.row::<Text>(reader).unwrap().0.selectable, 3);
    #[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
    let original = target(&scene, reader);
    for (request, value, expected) in [
        (1, "2 3 none change 12 13 5 10\n生", "2:3:1:生"),
        (2, "3 5 none change 17 13 8 10\n🌊", "3:5:1:🌊"),
        (3, "0 0 none change\n", "0:0:0:"),
    ] {
        let event = Event::Native {
            target: target(&scene, reader),
            kind: exact_scene::NativeEvent::SelectionChange,
            request,
            value: value.into(),
        };
        assert_eq!(engine.post(event), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        #[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
        {
            let answer = engine.native_decision();
            assert_eq!(
                (answer.request, answer.node, answer.generation),
                (request, reader, original.generation)
            );
        }
        show(&mut engine, &mut scene);
        assert_eq!(scene.row::<Text>(result).unwrap().1, expected);
    }
    #[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
    {
        assert_eq!(
            engine.post(Event::Native {
                target: original,
                kind: exact_scene::NativeEvent::SelectionChange,
                request: 4,
                value: "0 1 none change\n生".into(),
            }),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Dropped);
        assert_eq!(engine.native_decision().request, 3);
    }
}

#[test]
fn a_burst_of_edits_leaves_room_for_the_press_after_it() {
    let source = r#"component App:
  state draft = ""
  state saved = ""
  action save:
    saved = draft
  view:
    column:
      input bind=draft aria-label="Name"
      input bind=saved aria-label="Other"
      button "Save" press=save
"#;
    let mut engine = open(source).unwrap();
    let mut scene = Snapshot::default();
    show(&mut engine, &mut scene);
    let nodes = scene
        .item(scene.tables().roots[0])
        .unwrap()
        .children
        .to_vec();
    let edit = |node: u32, text: &str| Event::Text {
        node,
        text: text.into(),
    };
    for text in ["a", "b"] {
        assert_eq!(engine.post(edit(nodes[1], text)), Verdict::Queued);
    }
    let typed = "x".repeat(40);
    for end in 1..=typed.len() {
        assert_eq!(engine.post(edit(nodes[0], &typed[..end])), Verdict::Queued);
    }
    // An edit of another field cannot replace this one.
    assert_eq!(engine.post(edit(nodes[1], "c")), Verdict::Queued);
    assert_eq!(
        engine.post(Event::Press { node: nodes[2] }),
        Verdict::Queued
    );
    while engine.run() == Verdict::Accepted {}
    for slot in ["draft", "saved"] {
        assert_eq!(
            engine.slot_by_name(slot),
            Some(&exact_plan::Value::str(&typed)),
            "{slot}"
        );
    }
}
