use super::*;

#[cfg(feature = "commands")]
#[test]
fn a_range_hears_the_start_and_one_end_of_each_press() {
    use exact_engine_api::ContactEdge::{Cancel, Down, Up};
    let plan = contract::compile(
        r#"component App:
  state log = "log: "
  state off = false
  action down(e: PointerEvent):
    log = log + `down ${e.pointerType} ${e.offsetX} ${e.clientX} ${e.buttons} ${e.pressure} ${e.shiftKey}, `
  action up(e: PointerEvent):
    log = log + `up ${e.buttons}, `
  action cancel:
    log = log + "cancel, "
  action lock:
    off = true
  view:
    column:
      input type="range" pointerdown=down pointerup=up pointercancel=cancel disabled=off aria-label="Page" testId="page"
      input type="range" pointerdown=down pointerup=up aria-label="Volume" testId="volume"
      button "Lock" press=lock testId="lock"
      text log
"#,
    )
    .unwrap();
    let policy = commands::Policy::read(&plan);
    let mut links = exact_core_link::dynamic_window(exact_core_plan::StyleColumn::Neutral, true);
    links.native = Some(&exact_core_plan::native_tables::NativeTables::GTK);
    let host: Host = Host::boot_product(plan, "/", (), (), (320, 200), links).unwrap();
    let [page, volume, lock] = ["page", "volume", "lock"].map(|id| target(&host, id));
    let replaced = Target {
        generation: page.generation + 1,
        ..page
    };
    let contact = |target, edge| {
        let at = exact_engine_api::MouseRelease {
            client: [30., 9.],
            border: Some([10., 5.]),
            modifiers: 1,
            detail: 1,
        };
        let contact = exact_engine_api::Contact {
            edge,
            at,
            pointer: exact_engine_api::PointerType::Pen,
            pressure: 0.25,
            moved: [0.; 2],
            aim: None,
        };
        Action::Contact(target, Box::new(contact))
    };
    let frames = replies_with::<true>(
        host,
        [
            Action::Presented(1),
            contact(page, Down),
            Action::Presented(2),
            contact(page, Cancel),
            Action::Presented(3),
            // Without a `pointercancel` handler the press ends with `pointerup`.
            contact(volume, Cancel),
            Action::Presented(4),
            contact(lock, Down),
            Action::Press(lock),
            Action::Presented(5),
            // A disabled range starts no press, and ends the one it had.
            contact(page, Down),
            contact(replaced, Up),
            contact(page, Up),
            Action::Presented(6),
            Action::End,
        ],
        Options {
            commands: Some(policy),
            ..Default::default()
        },
    );
    let last = frames.last().unwrap();
    let log = last.controls.iter().find(|c| c.title.starts_with("log: "));
    assert_eq!(
        log.unwrap().title,
        "log: down pen 10 30 1 0.25 true, cancel, up 0, up 0,"
    );
}

#[test]
fn seeded_pointer_events_require_a_presenter_that_sends_them() {
    use exact_linux_api::{describe, encode, Provider};
    let root = tempfile::tempdir().unwrap();
    let app = |attributes: &str| {
        let source = format!(
            "component App\n  state held = false\n  action hold\n    held = true\n  action over(inside: bool)\n    held = inside\n  action cross(inside: bool, e: PointerEvent)\n    held = inside && e.shiftKey\n  view\n    box width=40 height=40 {attributes}\n      text \"Hold\"\n"
        );
        let plan = contract::compile(&source).unwrap();
        let app = describe(root.path(), &plan, false)?;
        let bytes = encode(&app, &plan)?;
        let marked = bytes.windows(9).any(|w| w == b"-pointers");
        Ok::<_, String>((app.provider(&plan), marked))
    };
    for attributes in ["", "hover=over"] {
        let heard = app(attributes).unwrap();
        assert_eq!(heard, (Provider::Plain, false), "{attributes}");
    }
    assert_eq!(app("hover=cross").unwrap(), (Provider::Commands, true));
    for event in [
        "pointerdowncapture",
        "pointerdown",
        "pointermove",
        "pointerup",
        "pointercancel",
    ] {
        let heard = app(&format!("{event}=hold touch-action=\"none\"")).unwrap();
        assert_eq!(heard, (Provider::Commands, true), "{event}");
    }
    let refusal = app("pointerdown=hold touch-action=\"pan-y\"").unwrap_err();
    assert!(refusal.contains("touch-action=\"none\""), "{refusal}");
}

#[cfg(feature = "commands")]
#[test]
fn seeded_a_box_hears_the_moves_of_a_pointer_and_joins_those_that_wait() {
    use exact_engine_api::ContactEdge::{Cancel, Down, Move, Over, Up};
    let plan = contract::compile(
        r#"component App:
  state log = "log: "
  action down(e: PointerEvent):
    log = log + `down ${e.button} ${e.buttons}, `
  action move(e: PointerEvent):
    log = log + `move ${e.button} ${e.buttons} ${e.offsetX} ${e.movementX} ${e.movementY} ${e.getModifierState("CapsLock")}, `
  action up(e: PointerEvent):
    log = log + `up ${e.button} ${e.buttons}, `
  view:
    column:
      box width=40 height=20 pointerdown=down pointermove=move pointerup=up testId="pad"
      text log
"#,
    )
    .unwrap();
    let policy = commands::Policy::read(&plan);
    let mut links = exact_core_link::dynamic_window(exact_core_plan::StyleColumn::Neutral, true);
    links.native = Some(&exact_core_plan::native_tables::NativeTables::GTK);
    let host: Host = Host::boot_product(plan, "/", (), (), (320, 200), links).unwrap();
    let pad = target(&host, "pad");
    let contact = |edge, x: f32, moved: [f32; 2], modifiers| {
        let contact = exact_engine_api::Contact {
            edge,
            at: exact_engine_api::MouseRelease {
                client: [x, 5.],
                border: Some([x, 5.]),
                modifiers,
                detail: 1,
            },
            pointer: exact_engine_api::PointerType::Mouse,
            pressure: 0.,
            moved,
            aim: None,
        };
        Action::Contact(pad, Box::new(contact))
    };
    let frames = replies_with::<true>(
        host,
        [
            // These wait for the first frame. A move joins the one before it, unless the button or
            // the keys changed between them.
            contact(Over, 1., [1., 0.], 0),
            contact(Over, 3., [2., 1.], 0),
            contact(Down, 3., [0.; 2], 0),
            contact(Move, 4., [1., 0.], 0),
            contact(Move, 9., [5., -2.], 0),
            contact(Move, 10., [1., 0.], exact_core_plan::CAPS_LOCK),
            contact(Cancel, 10., [0.; 2], 0),
            contact(Up, 10., [0.; 2], 0),
            Action::Presented(1),
            Action::Presented(2),
            Action::Presented(3),
            Action::Presented(4),
            Action::Presented(5),
            Action::Presented(6),
            Action::Presented(7),
            Action::End,
        ],
        Options {
            commands: Some(policy),
            ..Default::default()
        },
    );
    let last = frames.last().unwrap();
    let log = last.controls.iter().find(|c| c.title.starts_with("log: "));
    assert_eq!(
        log.unwrap().title,
        "log: move -1 0 3 3 1 false, down 0 1, move -1 1 9 6 -2 false, move -1 1 10 1 0 true, up 0 0, up 0 0,"
    );
}

#[cfg(feature = "commands")]
#[test]
fn seeded_a_pointer_event_names_its_target_and_a_contact_of_one_pixel() {
    use exact_engine_api::ContactEdge::{Down, Move, Up};
    let plan = contract::compile(
        r#"component App:
  state log = "log: "
  action hear(e: PointerEvent):
    log = log + `${e.target} ${e.width}x${e.height}, `
  view:
    column id="page" width=300 height=150:
      box id="outer" width=80 height=60 pointerdown=hear pointermove=hear pointerup=hear testId="outer":
        box id="inner" width=40 height=30:
          box id="_exact_box" width=20 height=20
      box id="after" width=80 height=20
      text log
"#,
    )
    .unwrap();
    let policy = commands::Policy::read(&plan);
    let mut links = exact_core_link::dynamic_window(exact_core_plan::StyleColumn::Neutral, true);
    links.native = Some(&exact_core_plan::native_tables::NativeTables::GTK);
    let host: Host = Host::boot_product(plan, "/", (), (), (320, 200), links).unwrap();
    let outer = target(&host, "outer");
    let contact = |edge, at: [f32; 2], aim| {
        let contact = exact_engine_api::Contact {
            edge,
            at: exact_engine_api::MouseRelease {
                client: at,
                border: Some(at),
                modifiers: 0,
                detail: 1,
            },
            pointer: exact_engine_api::PointerType::Mouse,
            pressure: 0.,
            moved: [0.; 2],
            aim,
        };
        Action::Contact(outer, Box::new(contact))
    };
    let mut steps = Vec::new();
    for (i, (edge, at, aim)) in [
        // A box that the build named gives the one around it.
        (Down, [5., 5.], Some([5., 5.])),
        (Move, [60., 50.], Some([60., 50.])),
        (Move, [5., 70.], Some([5., 70.])),
        (Move, [200., 100.], Some([200., 100.])),
        (Move, [500., 5.], Some([500., 5.])),
        // The element holds the pointer, and a finger keeps the point of its press.
        (Move, [5., 5.], None),
        (Up, [60., 50.], Some([5., 5.])),
    ]
    .into_iter()
    .enumerate()
    {
        // The last move before the element holds the pointer and the first one after it wait for
        // the same frame.
        let shown = match i {
            4 | 5 => 0..0,
            6 => 5..8,
            _ => i as u64 + 1..i as u64 + 2,
        };
        steps.extend(shown.map(Action::Presented));
        steps.push(contact(edge, at, aim));
    }
    steps.extend([Action::Presented(8), Action::End]);
    let frames = replies_with::<true>(
        host,
        steps,
        Options {
            commands: Some(policy),
            ..Default::default()
        },
    );
    let last = frames.last().unwrap();
    let log = last.controls.iter().find(|c| c.title.starts_with("log: "));
    assert_eq!(
        log.unwrap().title,
        "log: inner 1x1, outer 1x1, after 1x1, page 1x1, 1x1, outer 1x1, inner 1x1,"
    );
}

#[test]
fn a_fixed_box_names_the_elements_around_it_that_hear_hover() {
    let plan = contract::compile(
        r#"component App:
  state over = false
  action hover(on: bool):
    over = on
  view:
    column width=300 height=200:
      box width=100 height=40 hover=hover testId="outer":
        box width=100 height=40:
          box width=100 height=40 hover=hover testId="inner":
            text "Page"
            box hover=hover pointer-events="none" testId="passed":
              box position="fixed" left=200 top=0 width=60 height=60 pointer-events="auto" testId="fixed":
                text "Fixed"
"#,
    )
    .unwrap();
    let host: Host =
        Host::boot_product(plan, "/", (), (), (320, 200), api::desktop_links()).unwrap();
    let [outer, inner, passed, fixed] =
        ["outer", "inner", "passed", "fixed"].map(|id| target(&host, id));
    let frames = replies(host, [Action::Presented(1), Action::End]);
    let controls = &frames[0].controls;
    let shown = controls.iter().find(|c| c.target == fixed).unwrap();
    let around = shown.around.as_ref().unwrap();
    assert_eq!(
        around.hovers,
        [(passed, false), (inner, false), (outer, false)]
    );
}
