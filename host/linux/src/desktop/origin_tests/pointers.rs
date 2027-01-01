use super::*;

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_checkbox_saves_the_click_before_close() {
    for request in [false, true] {
        let saved = saved_by_controls(
            r#"  state marked = false
  action mark(value: bool):
    marked = value
  action keep(e: MouseEvent):
    write notes.add(Note(title=`${marked} ${e.shiftKey}`, updatedAt=1))"#,
            r#"input type="checkbox" checked=marked change=mark press=keep aria-label="Mark""#,
            |list, input| {
                let shift = crate::Held {
                    shift: true,
                    ..Default::default()
                };
                let release = shift.release([10., 12.], Some([2., 4.]), 1);
                let mark = target(list, "Mark").unwrap();
                input.send(Action::Check(mark, Some(release))).unwrap();
                if request {
                    input.send(Action::RequestClose).unwrap();
                }
            },
        );
        assert_eq!(saved, ["true true"], "request close: {request}");
    }
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_hover_writes_only_from_live_pointer_targets() {
    let saved = saved_by_controls(
        r#"  state trace = ""
  state locked = false
  action mark(tag: string, inside: bool):
    trace = trace + tag + (inside ? "+" : "-")
  action lock(inside: bool):
    locked = true
    trace = trace + (inside ? "L" : "!")
  action keep(inside: bool):
    write notes.add(Note(title=trace + (inside ? "in" : "out"), updatedAt=1))"#,
        r#"column testId="group" hover=mark("G"):
          button "Lock" hover=lock disabled=locked
        column pointer-events="none":
          button "Blocked" hover=mark("B")
          button "Keep" pointer-events="auto" hover=keep"#,
        |list, input| {
            let group = list
                .controls
                .iter()
                .find(|c| c.meta.test_id.as_deref() == Some("group"))
                .unwrap();
            assert!(group.group && !group.meta.has_press);
            let lock = target(list, "Lock").unwrap();
            let keep = target(list, "Keep").unwrap();
            let stale = Target {
                generation: keep.generation + 1,
                ..keep
            };
            for (t, inside) in [
                (stale, true),
                (group.target, true),
                (lock, true),
                (lock, false),
                (group.target, false),
                (target(list, "Blocked").unwrap(), true),
                (keep, true),
                (keep, false),
            ] {
                input
                    .send(Action::Hover(t, inside.then_some([0.; 4]), None))
                    .unwrap();
            }
        },
    );
    assert_eq!(saved, ["G+LG-in", "G+LG-out"]);
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_hover_reads_the_pointer() {
    use exact_engine_api::{Crossing, MouseRelease};
    let saved = saved_by_controls(
        r#"  action over(inside: bool, e: PointerEvent):
    write notes.add(Note(title=`${inside} ${e.target} ${e.clientX} ${e.offsetX} ${e.buttons} ${e.pressure} ${e.shiftKey}`, updatedAt=1))"#,
        r#"box id="pad" testId="pad" border-width=2 border-style="solid" border-color="black" hover=over:
          text "Pad""#,
        |list, input| {
            let mut controls = list.controls.iter();
            let pad = controls.find(|c| c.meta.test_id.as_deref() == Some("pad"));
            let pad = pad.unwrap().target;
            let at = MouseRelease {
                client: [18., 8.],
                border: Some([10., 4.]),
                modifiers: 1,
                detail: 1,
            };
            let mouse = Crossing { at, buttons: 4 };
            let bounds = Some([8., 4., 50., 20.]);
            for (bounds, mouse) in [(bounds, Some(Box::new(mouse))), (None, None)] {
                input.send(Action::Hover(pad, bounds, mouse)).unwrap();
            }
        },
    );
    // A leave without a place has zeros.
    assert_eq!(
        saved,
        ["false pad 0 0 0 0 false", "true pad 18 8 4 0.5 true"]
    );
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_range_saves_each_normalized_commit_before_close() {
    use exact_core_engine::forms::ControlEdit::{Adjust, Commit};
    let saved = saved_by_controls(
        r#"  state level = 0
  state inputs = 0
  action preview(v: number):
    level = v
    inputs = inputs + 1
  action commit(v: number):
    write notes.add(Note(title=`${level}/${v}/${inputs}`, updatedAt=1))"#,
        r#"input type="range" value=level min=0 max=10 step=2 input=preview change=commit aria-label="Level""#,
        |list, input| {
            let t = target(list, "Level").unwrap();
            let slide = |value, commit| Adjust { value, commit };
            for edit in [
                slide(3.8, false),
                slide(7.8, false),
                Commit(7.8),
                slide(2.1, true),
            ] {
                input.send(Action::Control(t, edit)).unwrap();
            }
        },
    );
    assert_eq!(saved, ["2/2/3", "8/8/2"]);
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_range_ends_a_press_that_disables_it() {
    use exact_engine_api::{Contact, ContactEdge, MouseRelease, PointerType};
    let saved = saved_by_controls(
        r#"  state held = false
  action begin:
    held = true
    write notes.add(Note(title="Begin", updatedAt=1))
  action finish(e: PointerEvent):
    write notes.add(Note(title=`End ${e.pointerType} ${e.buttons}`, updatedAt=1))"#,
        r#"input type="range" value=4 disabled=held pointerdown=begin pointerup=finish aria-label="Level""#,
        |list, input| {
            let level = target(list, "Level").unwrap();
            let replaced = Target {
                generation: level.generation + 1,
                ..level
            };
            let left = Target {
                visit: level.visit - 1,
                ..level
            };
            // The slider hears one press: it is disabled when the second starts.
            for (t, edge) in [
                (level, ContactEdge::Down),
                (level, ContactEdge::Down),
                (replaced, ContactEdge::Cancel),
                (left, ContactEdge::Cancel),
                (level, ContactEdge::Cancel),
            ] {
                let at = MouseRelease {
                    client: [8., 8.],
                    border: Some([4., 4.]),
                    modifiers: 0,
                    detail: 1,
                };
                let contact = Contact {
                    edge,
                    at,
                    pointer: PointerType::Touch,
                    pressure: 0.,
                    moved: [0.; 2],
                    aim: None,
                };
                input.send(Action::Contact(t, Box::new(contact))).unwrap();
            }
        },
    );
    assert_eq!(saved, ["Begin", "End touch 0"]);
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_elements_hear_the_pointer() {
    use exact_engine_api::{Contact, ContactEdge, MouseRelease, PointerType};
    let saved = saved_by_controls(
        r#"  state way = 0
  action begin:
    write notes.add(Note(title="Talk", updatedAt=1))
  action slide(e: PointerEvent):
    way = way + e.movementX
  action finish(e: PointerEvent):
    write notes.add(Note(title=`Way ${way}`, updatedAt=1))"#,
        r#"button "Talk" pointerdown=begin
        box testId="grip" pointermove=slide pointerup=finish:
          text "Grip""#,
        |list, input| {
            let talk = target(list, "Talk").unwrap();
            let mut controls = list.controls.iter();
            let grip = controls.find(|c| c.meta.test_id.as_deref() == Some("grip"));
            let grip = grip.unwrap().target;
            for (t, edge, way) in [
                (talk, ContactEdge::Down, 0.),
                (talk, ContactEdge::Up, 0.),
                (grip, ContactEdge::Down, 0.),
                (grip, ContactEdge::Move, 3.),
                (grip, ContactEdge::Move, 4.),
                (grip, ContactEdge::Up, 0.),
            ] {
                let at = MouseRelease {
                    client: [8., 8.],
                    border: Some([4., 4.]),
                    modifiers: 0,
                    detail: 1,
                };
                let contact = Contact {
                    edge,
                    at,
                    pointer: PointerType::Mouse,
                    pressure: 0.5,
                    moved: [way, 0.],
                    aim: None,
                };
                input.send(Action::Contact(t, Box::new(contact))).unwrap();
            }
        },
    );
    assert_eq!(saved, ["Talk", "Way 7"]);
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_containers_hear_a_press_first() {
    use exact_engine_api::{Contact, ContactEdge, MouseRelease, PointerType};
    let saved = saved_by_controls(
        r#"  state trace = ""
  action first:
    trace = "1"
  action second(e: PointerEvent):
    trace = trace + "2"
    if e.target == "stop":
      stopPropagation()
  action keep(e: PointerEvent):
    write notes.add(Note(title=`${trace} ${e.target}`, updatedAt=1))"#,
        r#"column pointerdowncapture=first:
          column pointerdowncapture=second:
            button "Off" id="off" disabled=true pointerdown=keep
            button "On" id="on" pointerdown=keep
            button "Stop" id="stop" pointerdown=keep"#,
        |list, input| {
            let [off, on, stop] = ["Off", "On", "Stop"].map(|name| target(list, name).unwrap());
            let replaced = Target {
                generation: on.generation + 1,
                ..on
            };
            for (t, edge) in [
                (off, ContactEdge::Early),
                (off, ContactEdge::Down),
                (stop, ContactEdge::Early),
                (stop, ContactEdge::Down),
                (replaced, ContactEdge::Early),
                (on, ContactEdge::Early),
                (on, ContactEdge::Down),
            ] {
                let contact = Contact {
                    edge,
                    at: MouseRelease {
                        client: [8., 8.],
                        border: Some([4., 4.]),
                        modifiers: 0,
                        detail: 1,
                    },
                    pointer: PointerType::Mouse,
                    pressure: 0.5,
                    moved: [0.; 2],
                    aim: Some([4., 4.]),
                };
                input.send(Action::Contact(t, Box::new(contact))).unwrap();
            }
        },
    );
    assert_eq!(saved, ["12 off", "12 on"]);
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_select_reads_the_formats_of_the_shown_field() {
    let saved = saved_by_controls(
        r#"  action keep(s: MarkdownSelection):
    write notes.add(Note(title=`${s.formats}/${s.mixed}/${s.link}/${s.unavailable}/${s.atom}`, updatedAt=1))"#,
        r#"textarea markup="markdown" value="**a**" select=keep aria-label="Draft"
        textarea markup="markdown" value="**a**" select=keep readonly=true aria-label="Locked""#,
        |list, input| {
            let send = |target, formats: &str| {
                let selection = exact_engine_api::MarkdownSelection {
                    formats: formats.into(),
                    mixed: true,
                    link: "l".into(),
                    unavailable: "u".into(),
                };
                let action = Action::Formats(target, Box::new(selection));
                input.send(action).unwrap();
            };
            let field = |label: &str| {
                let named = |c: &&Control| c.kind == Kind::Field && c.name == label;
                let c = list.controls.iter().find(named).unwrap();
                assert!(c.meta.has_select);
                c.target
            };
            let draft = field("Draft");
            let stale = Target {
                generation: draft.generation + 1,
                ..draft
            };
            send(stale, "stale");
            send(field("Locked"), "locked");
            send(draft, "bold");
        },
    );
    assert_eq!(saved, ["bold/true/l/u/"]);
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_paragraph_reports_its_selection() {
    let saved = saved_by_controls(
        r#"  action remember(e: Selection):
    write notes.add(Note(title=`${e.text} ${e.start}-${e.end}`, updatedAt=1))"#,
        r#"text "Some words" user-select="text" selectionchange=remember testId="body""#,
        |list, input| {
            let mut controls = list.controls.iter();
            let body = controls.find(|c| c.meta.test_id.as_deref() == Some("body"));
            let body = body.unwrap().target;
            let replaced = Target {
                generation: body.generation + 1,
                ..body
            };
            for (t, text, start) in [(replaced, "Some", 0), (body, "words", 5), (body, "", 0)] {
                let selection = exact_engine_api::TextSelection {
                    text: text.into(),
                    start,
                    lines: vec![],
                };
                input.send(Action::Select(t, Box::new(selection))).unwrap();
            }
        },
    );
    assert_eq!(saved, [" 0-0", "words 5-10"]);
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_action_clears_the_selection() {
    let project = tempfile::tempdir().unwrap();
    let source = with_controls(
        "  action clear:\n    removeAllRanges()",
        r#"button "Clear" press=clear"#,
    );
    device(
        project.path(),
        &source,
        LaunchUrl::default(),
        |input, pages| {
            let list = wait_for(input, pages, |f| target(f, "Clear").is_some());
            assert!(!list.unselect);
            input.send(Action::Presented(list.receipt.id)).unwrap();
            let clear = target(&list, "Clear").unwrap();
            input.send(Action::Press(clear)).unwrap();
            wait_for(input, pages, |f| f.unselect);
        },
    );
}
