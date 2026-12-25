//! A wheel sample covers motion already waiting for this window (LLP 1197 D1).
use exact_windows::{Display, Input};
use Input::*;

fn list_source() -> String {
    let rows = (0..200)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    r##"component App
  state picked = -1
  action pick(n: number)
    picked = n
  action reach
    picked = picked + 1
  view
    list virtualized=true listStyle="none" estimated-item-height=24 width="100%" height="100%"
      for n in [ROWS] key=n
        button press=pick(n) height=24 width="100%" background-color="#123456" testId=`row-${n}`
          text `Row ${n} / ${picked}` testId=`label-${n}`
"##
    .replace("ROWS", &rows)
}

fn display(source: &str) -> Display {
    let plan = contract::compile(source).unwrap();
    let mut host = Display::boot(plan, (180, 120), 96).unwrap();
    host.dispatch(Expose, |f, _| Ok(f)).unwrap();
    host
}

fn list() -> Display {
    display(&list_source())
}

fn offset(h: &Display) -> f32 {
    h.host.presented().unwrap().scrollers[0].offset
}

#[test]
fn seeded_jump_shows_the_settled_window_and_cancels_the_queued_press() {
    let mut reference = list();
    let mut window = list();
    let step = || Wheel(20, 10, 96.);
    for _ in 0..32 {
        reference.dispatch(step(), |f, _| Ok(f)).unwrap();
    }
    let expected = reference.host.presented().unwrap();
    assert_eq!(offset(&reference), 3072.);
    let targets = window.targets();
    let mut events = (1..32)
        .map(|_| step())
        .chain([Down(20, 10), Up(20, 10)])
        .map(|e| targets.capture(e))
        .collect::<Vec<_>>()
        .into_iter();
    let mut pending = None;
    let event = window
        .sample(targets.capture(step()), &mut pending, || events.next())
        .unwrap();
    let mut frames = 0;
    window
        .deliver(event, |frame, _| {
            assert_eq!(frame.pixels.len(), expected.frame.pixels.len());
            assert!(
                frame.pixels == expected.frame.pixels,
                "blank or stale viewport"
            );
            frames += 1;
            Ok(frame)
        })
        .unwrap();
    assert_eq!(frames, 1);
    assert_eq!(offset(&window), offset(&reference));

    for event in [pending.take().unwrap(), events.next().unwrap()] {
        window.deliver(event, |f, _| Ok(f)).unwrap();
    }
    assert_eq!(
        window.host.text("label-128").as_deref(),
        Some("Row 128 / -1")
    );
    for event in [Down(20, 10), Up(20, 10)] {
        window
            .deliver(targets.capture(event), |f, _| Ok(f))
            .unwrap();
        reference.dispatch(event, |f, _| Ok(f)).unwrap();
    }
    assert!(window.host.presented().unwrap().frame == reference.host.presented().unwrap().frame);
    assert_eq!(
        window.host.text("label-128").as_deref(),
        Some("Row 128 / 128")
    );
    assert!(events.next().is_none());
}

#[test]
fn seeded_reversal_cursor_move_and_close_keep_order() {
    let mut window = list();
    let targets = window.targets();
    let mut queue = [
        Wheel(20, 10, 24.),
        Wheel(20, 10, -12.),
        Wheel(20, 11, -4.),
        Close,
    ]
    .into_iter()
    .map(|e| targets.capture(e));
    let mut pending = None;
    let mut input = targets.capture(Wheel(20, 10, 24.));
    for expected in [48., 36., 32.] {
        let event = window.sample(input, &mut pending, || queue.next()).unwrap();
        window.deliver(event, |f, _| Ok(f)).unwrap();
        assert_eq!(offset(&window), expected);
        input = pending.take().unwrap();
    }
    assert!(!window
        .deliver(input, |_, _| panic!("redraw on close"))
        .unwrap());
    assert!(queue.next().is_none());
}

#[test]
fn seeded_fractional_turns_keep_rounding_and_bound_the_drain() {
    let mut window = list();
    window.dispatch(Wheel(20, 10, 3072.), |f, _| Ok(f)).unwrap();
    let targets = window.targets();
    let mut remaining = 100;
    let mut pending = None;
    let event = window
        .sample(
            window.targets().capture(Wheel(20, 10, 0.4)),
            &mut pending,
            || {
                remaining -= 1;
                Some(targets.capture(Wheel(20, 10, 0.4)))
            },
        )
        .unwrap();
    window.deliver(event, |f, _| Ok(f)).unwrap();
    assert_eq!(remaining, 37);
    let expected = (0..64).fold(3072_f32, |at, _| at + 0.4);
    assert_ne!(expected, 3072. + 64. * 0.4);
    assert_eq!(offset(&window), expected);
    assert!(pending.is_none());
}

#[test]
fn seeded_edge_stops_before_polling_again() {
    let mut window = list();
    let targets = window.targets();
    let mut polls = 0;
    let event = window
        .sample(
            window.targets().capture(Wheel(20, 10, 4000.)),
            &mut None,
            || {
                polls += 1;
                assert_eq!(polls, 1);
                Some(targets.capture(Wheel(20, 10, 1000.)))
            },
        )
        .unwrap();
    window.deliver(event, |f, _| Ok(f)).unwrap();
    assert_eq!(offset(&window), 200. * 24. - 120.);
    let event = window
        .sample(
            window.targets().capture(Wheel(20, 10, 1.)),
            &mut None,
            || panic!("past end"),
        )
        .unwrap();
    window
        .deliver(event, |_, _| panic!("idle repaint"))
        .unwrap();
}

#[test]
fn seeded_armed_deadline_and_unshown_resize_prevent_sampling() {
    let plan = contract::compile(
        r#"component App:
  state n = 0
  task count mount:
    every(8, tick)
  action tick():
    n = n + 1
  view:
    scroll(height=40):
      text(`Tick ${n}`, height=200)
"#,
    )
    .unwrap();
    let mut clocked = Display::boot(plan, (180, 120), 96).unwrap();
    clocked.host.lend_clock(Box::new(|| 0.)).unwrap();
    clocked.dispatch(Expose, |f, _| Ok(f)).unwrap();
    let deadline = clocked.host.deadline().unwrap();
    let mut resized = list();
    resized.host.resize((180, 144)).unwrap();
    for window in [&mut clocked, &mut resized] {
        let event = window
            .sample(
                window.targets().capture(Wheel(20, 10, 12.)),
                &mut None,
                || panic!("unexpected poll"),
            )
            .unwrap();
        window.deliver(event, |f, _| Ok(f)).unwrap();
        assert_eq!(offset(window), 12.);
    }
    assert_eq!(clocked.host.deadline(), Some(deadline));
}

#[test]
fn seeded_queued_wheel_stops_at_a_new_physical_transform() {
    let mut window = list();
    let targets = window.targets();
    let turns = [24., -8.].map(|d| targets.capture(Wheel(20, 10, d)));
    let [first, before_scale] = turns;
    let event = window.sample(first, &mut None, || None).unwrap();
    window.deliver(event, |f, _| Ok(f)).unwrap();
    window
        .dispatch(Resize((270, 180), 144), |f, _| Ok(f))
        .unwrap();
    let stale = window
        .sample(before_scale, &mut None, || panic!("stale wheel"))
        .unwrap();
    window
        .deliver(stale, |_, _| panic!("retargeted wheel"))
        .unwrap();
    assert_eq!(offset(&window), 24.);
    let current = targets.capture(Wheel(250, 160, -8.));
    let event = window.sample(current, &mut None, || None).unwrap();
    window.deliver(event, |f, _| Ok(f)).unwrap();
    assert_eq!(offset(&window), 16.);
}

#[test]
fn seeded_a_restored_window_shows_the_rows_of_its_old_place() {
    // Each end the reader reaches changes every label.
    let open = |end: &str| {
        let source = list_source().replace("list virtualized", &format!("list {end} virtualized"));
        let mut window = display(&source);
        window.dispatch(Wheel(20, 10, 9000.), |f, _| Ok(f)).unwrap();
        assert_eq!(offset(&window), 4680.);
        window
    };
    let steps = [(480, 4320.), (144, 4656.), (132, 4668.)];
    for (end, turn, steps) in [
        ("", 0., &steps[..]),
        ("", 0., &[]),
        ("", 48., &[]),
        ("reachend=reach", 0., &[]),
    ] {
        let reference = open(end).host.presented().unwrap().frame.pixels.clone();
        let mut window = open(end);
        for input in [Size(180, 720), Wheel(20, 10, turn)] {
            window.dispatch(input, |f, _| Ok(f)).unwrap();
            assert_eq!(offset(&window), 4080.);
        }
        for &(height, shown) in steps {
            window.dispatch(Size(180, height), |f, _| Ok(f)).unwrap();
            assert_eq!(offset(&window), shown);
        }
        let mut frames = 0;
        let shown = |f: exact_windows::Frame, _| {
            frames += 1;
            assert!(f.pixels == reference, "{end} after a turn of {turn}");
            Ok(f)
        };
        window.dispatch(Size(180, 120), shown).unwrap();
        assert!(frames > 0);
        assert_eq!(offset(&window), 4680.);
        // The reader never left the end, so a small turn up reaches it no second time.
        let mut reference = open(end);
        for window in [&mut window, &mut reference] {
            window.dispatch(Wheel(20, 10, -12.), |f, _| Ok(f)).unwrap();
        }
        assert!(same(&window, &reference), "{end} up after a turn of {turn}");
    }
}

fn same(a: &Display, b: &Display) -> bool {
    let [a, b] = [a, b].map(|w| &w.host.presented().unwrap().frame.pixels);
    a == b
}

#[test]
fn seeded_rows_follow_the_old_place_when_the_content_changes() {
    let press = |window: &mut Display, y| {
        for input in [Down(20, y), Up(20, y)] {
            window.dispatch(input, |f, _| Ok(f)).unwrap();
        }
    };
    // Each press changes the number of rows to `other` or back.
    let open = |other: u32| {
        let source = list_source()
            .replace("state picked = -1", "state count = 200")
            .replace(
                "picked = n",
                &format!("count = count == 200 ? {other} : 200"),
            )
            .replace("picked = picked + 1", "count = 0")
            .replace("${picked}", "row")
            .replace(
                "] key=n",
                ", 200, 201, 202, 203, 204].slice(0, count) key=n",
            );
        let mut window = display(&source);
        window.dispatch(Wheel(20, 10, 9000.), |f, _| Ok(f)).unwrap();
        assert_eq!(offset(&window), 4680.);
        window
    };
    // Rows arrive in the taller window, after a turn at its end.
    let (mut window, mut reference) = (open(205), open(205));
    for input in [Size(180, 720), Wheel(20, 10, 48.)] {
        window.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    press(&mut window, 30);
    assert_eq!(offset(&window), 4200.);
    window.dispatch(Size(180, 120), |f, _| Ok(f)).unwrap();
    press(&mut reference, 30);
    assert_eq!(offset(&window), 4680.);
    assert!(same(&window, &reference), "after new rows");

    // Most rows leave and return in one window.
    let (mut window, reference) = (open(10), open(10));
    press(&mut window, 30);
    assert_eq!(offset(&window), 120.);
    window.dispatch(Wheel(20, 10, 48.), |f, _| Ok(f)).unwrap();
    press(&mut window, 30);
    assert_eq!(offset(&window), 4680.);
    assert!(same(&window, &reference), "after the old rows");
}

#[cfg(feature = "list-seek")]
#[test]
fn nearest_preserves_the_reading_position_if_the_row_is_visible_after_resize() {
    let plan = contract::compile(
        r#"component App
  action reveal
    scrollIntoView("rows", 1, block="nearest")
  view
    list id="rows" virtualized=true listStyle="none" estimated-item-height=40 width=100 height="100%"
      for n in [0, 1, 2, 3, 4] key=n
        button `Row ${n}` press=reveal width=100 height=40
"#,
    )
    .unwrap();
    let mut window = Display::boot(plan, (100, 100), 96).unwrap();
    // Row 1 starts at 40. Reveal it once fully visible and once clipped.
    for (input, expected) in [
        (Expose, 0.),
        (Wheel(5, 5, 48.), 48.),
        (Size(100, 180), 20.),
        (Down(5, 30), 20.),
        (Up(5, 30), 20.),
        (Size(100, 100), 48.),
        (Down(5, 5), 48.),
        (Up(5, 5), 40.),
    ] {
        window.dispatch(input, |frame, _| Ok(frame)).unwrap();
        assert_eq!(offset(&window), expected);
    }
}
