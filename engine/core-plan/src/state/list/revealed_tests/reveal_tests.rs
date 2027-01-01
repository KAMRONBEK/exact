//! Which rows stand when a keyed reveal moves the clip (LLP 1172.002.001).
use super::*;

const PORT: f64 = 800.;

fn list(height: f64) -> (Session, SlotId) {
    list_of(&height.to_string(), height)
}

fn list_of(height: &str, estimate: f64) -> (Session, SlotId) {
    let mut s = boot(&format!(
        r#"component App
  view
    list id="feed" virtualized=true listStyle="none" height=800 width=120 estimated-item-height={estimate} testId="window"
      for i in range(60) key=i
        view height={height}
"#
    ));
    let id = s.target("window").unwrap();
    settle(&mut s, id, 0.);
    (s, id)
}

/// Reveal a row at once and return where the host puts the clip.
fn reveal(
    s: &mut Session,
    id: SlotId,
    height: f64,
    row: usize,
    block: &str,
    offset: Option<f64>,
) -> f64 {
    let (from, end) = s.window_position(id).unwrap();
    let key = Value::Number(row as f64);
    let revealed = s.reveal_row("feed", &key, [block; 2], None, offset, false);
    assert!(revealed.unwrap().is_some());
    drain(s);
    let top = row as f64 * height;
    let bottom = top + height - PORT;
    let at = match block {
        "start" => top + offset.unwrap_or(0.),
        "end" => bottom,
        _ => from.clamp(top.min(bottom), top.max(bottom)),
    };
    at.clamp(0., end)
}

#[test]
fn an_instant_reveal_fills_the_port_it_moves_to() {
    // The clip moves before the next report, so rows beyond the revealed one must stand by then.
    for height in [2_000., 740., 500., 300.] {
        let (mut s, id) = list(height);
        for turn in 0..60 {
            let mut at = s.window_position(id).unwrap().0;
            for step in 0..40 + turn % 7 {
                at += if turn % 3 == 0 && step > 35 {
                    -20.
                } else {
                    20.
                };
                settle(&mut s, id, at.max(0.));
            }
            let rows = mounted_rows(&s, id);
            let (first, last) = (rows[0], rows[rows.len() - 1]);
            let (row, block, offset) = match turn % 5 {
                0 => (last, "start", None),
                1 => (first, "end", None),
                2 => (last, "nearest", None),
                3 => (first, "nearest", None),
                _ => (first, "start", Some(height - 100.)),
            };
            let at = reveal(&mut s, id, height, row, block, offset);
            let rows = mounted_rows(&s, id);
            assert!(
                rows[0] as f64 * height <= at
                    && (rows[rows.len() - 1] + 1) as f64 * height >= (at + PORT).min(60. * height),
                "{block} of row {row} at {at}: rows {rows:?} of {height}"
            );
            settle(&mut s, id, at);
        }
    }
}

#[test]
fn a_reveal_keeps_the_rows_when_they_do() {
    for (height, from, row, block, smooth) in [
        (300., 3_000., 11, "start", false),
        (300., 3_000., 11, "nearest", false),
        // The port is inside this row already.
        (3_000., 4_000., 1, "nearest", false),
        // A smooth reveal still shows the rows the reader is leaving.
        (300., 3_100., 13, "start", true),
    ] {
        let (mut s, id) = list(height);
        settle(&mut s, id, from);
        settle(&mut s, id, from + 20.);
        let (at, rows) = (s.window_position(id), mounted_rows(&s, id));
        let key = Value::Number(row as f64);
        let revealed = s.reveal_row("feed", &key, [block; 2], None, None, smooth);
        assert!(revealed.unwrap().is_some());
        let now = (s.window_position(id), mounted_rows(&s, id));
        assert_eq!(now, (at, rows), "{block} of row {row} of {height}");
    }
}

#[test]
fn an_offset_past_the_estimate_still_reaches_the_row() {
    let (mut s, id) = list_of("(i == 40 ? 2000 : 100)", 100.);
    let revealed = s.reveal_row(
        "feed",
        &Value::Number(40.),
        ["start"; 2],
        None,
        Some(1_500.),
        false,
    );
    assert!(revealed.unwrap().is_some());
    drain(&mut s);
    let rows = mounted_rows(&s, id);
    // The port ends 300 points past the row.
    assert!((40..43).all(|row| rows.contains(&row)), "{rows:?}");
}

#[test]
fn a_row_that_new_measurements_push_out_of_the_window_is_still_revealed() {
    // The two differences from the estimate cancel, so the prepared window looks settled.
    let height = "(i == 40 ? 400 : i == 41 ? 1600 : 1000)";
    let (mut s, id) = list_of(height, 1_000.);
    let key = Value::Number(40.);
    let revealed = s.reveal_row("feed", &key, ["start"; 2], None, Some(900.), false);
    // Row 40 is 400 points tall, so the port starts 500 points into the next one.
    let (row, offset) = revealed.unwrap().unwrap();
    let next = s.list(id).unwrap().mounted.iter();
    let next = next.filter(|m| m.child == Child::Row(41)).last();
    assert_eq!((Some(row), offset), (next.unwrap().slot, Some(500.)));
}

/// Reveal the last mounted row's element, in a new list unless it is `settled`. Return the row,
/// the mounted rows and how many the port shows.
fn reveal_last(
    row: &str,
    options: &str,
    (block, smooth): (&str, bool),
    settled: bool,
) -> (usize, Vec<usize>, isize) {
    let mut s = boot(&format!(
        r#"component App
  view
    list id="feed" virtualized=true listStyle="none" height=800 width=800 estimated-item-height=100 testId="window" {options}
      for i in range(200) key=i
        {row}
"#
    ));
    let id = s.target("window").unwrap();
    if settled {
        settle(&mut s, id, 0.);
    }
    let last = *mounted_rows(&s, id).last().unwrap();
    let element = s.target(&format!("item-{last}")).unwrap();
    s.prepare_reveal(element, [block; 2], smooth).unwrap();
    let port = s.core.scroll_port(id).unwrap().height / 100.;
    (last, mounted_rows(&s, id), port as isize)
}

#[cfg(not(exact_android_canvas))]
#[test]
fn a_revealed_element_brings_the_rows_that_its_list_will_show() {
    let row = "view height=100 testId=`item-${i}`";
    let inner = "scroll height=100\n          view height=40 testId=`item-${i}`";
    let border = r#"box-sizing="border-box" border-style="solid" border-width=300"#;
    // The first row the port shows, counted from the target's.
    for (row, options, block, first) in [
        (row, "", "start", 0),
        (row, border, "start", 0),
        // The offset of the inner scroller is the host's, so its whole box counts.
        (inner, "", "start", 0),
        (row, "scroll-padding-top=600", "start", -6),
        (row, "scroll-padding-bottom=600", "end", -1),
        // Padding takes what the target leaves free, and no more.
        (row, "scroll-padding-bottom=2000", "end", 0),
        (
            &row.replace("view", "view scroll-margin-top=300"),
            "",
            "start",
            -3,
        ),
    ] {
        if !cfg!(exact_host_appkit) && [row, options].concat().contains("scroll-") {
            // The styles of the portable configuration have no scroll spacing.
            continue;
        }
        for settled in [true, false] {
            let (last, rows, port) = reveal_last(row, options, (block, false), settled);
            for shown in first..first + port {
                let shown = last.saturating_add_signed(shown);
                assert!(
                    rows.contains(&shown),
                    "{block} {options} settled={settled}: {shown} of {rows:?}"
                );
            }
        }
    }
}

#[cfg(not(exact_android_canvas))]
#[test]
fn a_reveal_brings_the_row_below_its_target_where_the_host_ends() {
    // By the estimate a new list's last row is less than a viewport away, which AppKit glides.
    let far = "view height=400 testId=`item-${i}`";
    // Only a scroller moves its content. A clipped box leaves the target where it is.
    let clipped = r#"view height=2000 overflow="hidden"
          view height=1960
          view height=40 testId=`item-${i}`"#;
    // A margin that would take the target out of the window is cut. The host needs it there.
    let below = "view height=100 scroll-margin-bottom=3000 testId=`item-${i}`";
    let inside = "view height=100 scroll-margin-top=-3000 testId=`item-${i}`";
    for (row, how) in [
        (far, ("start", cfg!(exact_host_appkit))),
        (clipped, ("start", false)),
        (below, ("end", false)),
        (inside, ("start", false)),
    ] {
        if !cfg!(exact_host_appkit) && row.contains("scroll-") {
            continue;
        }
        for settled in [true, false] {
            let (last, rows, _) = reveal_last(row, "", how, settled);
            assert!(
                rows.contains(&last) && rows.contains(&(last + 1)),
                "settled={settled}: {last} of {rows:?} in {row}"
            );
        }
    }
}

#[cfg(not(exact_android_canvas))]
#[test]
fn a_reveal_measures_new_rows_above_its_target() {
    let mut s = boot(
        r#"component App
  state rows = range(80)
  action replace(items: number[])
    rows = items
  view
    list id="feed" listStyle="none" virtualized=true estimated-item-height=100 height=800 width=800 testId="window"
      for i in rows key=i
        view height=(i < 0 ? 140 : 100) testId=`item-${i}`
"#,
    );
    let id = s.target("window").unwrap();
    settle(&mut s, id, 0.);
    let items = Value::list((-2..80).map(|i| Value::Number(i.into())).collect());
    s.action(exact_plan::ActionsId(0), &[items]).unwrap();
    drain(&mut s);
    let target = s.target("item-3").unwrap();
    s.prepare_reveal(target, ["start"; 2], false).unwrap();
    let list = s.list(id).unwrap();
    assert_eq!(list.index.borrow().prefix(5), Some(2. * 140. + 3. * 100.));
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
#[test]
fn a_smooth_reveal_can_be_followed_to_a_row_that_its_estimates_misplace() {
    const PORT: f64 = 300.;
    let source = r#"component App
  view
    list id="feed" virtualized=true listStyle="none" height=300 width=120 estimated-item-height=40 testId="window"
      for i in range(200) key=i
        view height=(i % 3 == 0 ? 40 : 90)
"#;
    let top = |row: usize| {
        (0..row)
            .map(|i| if i % 3 == 0 { 40. } else { 90. })
            .sum::<f64>()
    };
    let boot = |from: f64| {
        let (mut s, id) = super::measurement_tests::uikit_list(source, PORT as i32);
        settle(&mut s, id, 0.);
        settle(&mut s, id, from);
        (s, id)
    };
    let smooth = |s: &mut Session, row: usize, block: &str| {
        let key = Value::Number(row as f64);
        let revealed = s.reveal_row("feed", &key, [block; 2], None, None, true);
        drain(s);
        revealed.unwrap().unwrap().0
    };
    let place = |s: &Session, row: usize| {
        let key = Value::Number(row as f64);
        s.window_row("feed", &key, None).unwrap()
    };
    for (from, row, block) in [(0., 60, "start"), (0., 60, "end"), (5_000., 3, "center")] {
        let (mut s, id) = boot(from);
        let mut at = s.window_position(id).unwrap().0;
        let on_screen = |s: &Session| -> Vec<_> {
            let rows = mounted_rows(s, id).into_iter().filter_map(|row| {
                let (_, y, height) = place(s, row);
                (y < at + PORT && y + height > at).then_some((row, y))
            });
            rows.collect()
        };
        let left = on_screen(&s);
        let slot = smooth(&mut s, row, block);
        assert!(left.len() > 3);
        assert_eq!(on_screen(&s), left, "the reader still sees these rows");
        for frame in 0.. {
            assert!(frame < 200, "row {row} was not reached from {from}");
            assert!(mounted_rows(&s, id).contains(&row), "dropped row {row}");
            let [_, y, _, height] = s.core().reader_frame(slot).unwrap().map(f64::from);
            let goal = match block {
                "start" => y,
                "end" => y + height - PORT,
                _ => y + (height - PORT) / 2.,
            };
            if goal == at {
                break;
            }
            let step = if (goal - at).abs() < 1. {
                goal - at
            } else {
                (goal - at) / 4.
            };
            // The host reports a running animation as it reports a gesture.
            let max = s.window_position(id).unwrap().1;
            s.report_list(id, at + step, max, true, crate::PLACEMENT_PIXEL);
            // The list moves the offset with the rows that it measures above the clip.
            at = s.report_window(id, at + step).unwrap().offset;
            drain(&mut s);
        }
        let measured = place(&s, row);
        assert!(
            measured.1 > 40. * row as f64,
            "row {row} stands at its estimate"
        );
        if from == 0. {
            // Every row on the way down was measured.
            assert_eq!(measured.1, top(row));
        }
    }
    // Once a person scrolls, the row leaves with the reveal. The end of the fling that the reveal
    // stopped is no such scroll.
    for live in [true, false] {
        let (mut s, id) = boot(0.);
        let max = s.window_position(id).unwrap().1;
        let gesture = |s: &mut Session, epoch, at, live| {
            let ack = exact_scroll_placement::Ack {
                sequence: 0,
                epoch,
                run: 0,
                applied: 0.,
                offset: at,
                cancelled: false,
            };
            s.acknowledge_list(id, ack);
            s.report_list(id, at, max, live, crate::PLACEMENT_PIXEL);
            settle(s, id, at);
        };
        gesture(&mut s, 1, 100., live);
        smooth(&mut s, 60, "start");
        gesture(&mut s, 1, 100., false);
        assert!(mounted_rows(&s, id).contains(&60));
        gesture(&mut s, 2, 200., true);
        assert!(!mounted_rows(&s, id).contains(&60));
    }
    // So does the row when the reveal stops on its way, as for a `scrollBy` or behind a dialog.
    let (mut s, id) = boot(0.);
    let max = s.window_position(id).unwrap().1;
    let report = |s: &mut Session, at, live| {
        s.report_list(id, at, max, live, crate::PLACEMENT_PIXEL);
        settle(s, id, at);
    };
    smooth(&mut s, 60, "start");
    for at in [30., 90.] {
        report(&mut s, at, true);
        assert!(mounted_rows(&s, id).contains(&60));
    }
    report(&mut s, 100., false);
    assert!(!mounted_rows(&s, id).contains(&60));
}
#[test]
fn fixed_views_shift_padded_reach_thresholds() {
    for (count, marked) in [(100, false), (100, true), (0, true)] {
        let plan = contract::compile(&format!(
            r#"component App:
  state count = {count}
  action reached:
    count = count + 1
  view:
    list testId="list" virtualized=true listStyle="none" height=90 width=120 box-sizing="border-box" padding-top=5 padding-bottom=9 estimated-item-height=30 reach-margin="7px" reachstart=reached reachend=reached:
      {mark}
      for i in range(count) key=i:
        view height=30
      {mark}
"#,
            mark = if marked { "view height=30" } else { "" }
        )).unwrap();
        let mut s = crate::boot_selected(
            &plan,
            1,
            Constraints::new(120 * 64, 250 * 64),
            "/",
            0.,
            crate::DYNAMIC.in_column(crate::StyleColumn::Ios),
        )
        .unwrap();
        drain(&mut s);
        let id = s.target("list").unwrap();
        if count == 0 {
            assert_eq!(s.report_window(id, 0.).unwrap().edge, None);
            continue;
        }
        // Both end boxes have the height of a row. The end moves by both heights.
        let start = 5. + 30. + 7.;
        let end = 5. + 3000. + if marked { 60. } else { 0. } - 30. - 90. - 7.;
        for (at, edge) in [
            (start, None),
            (start - 1., Some(EventKind::Reachstart)),
            (end, None),
            (end + 1., Some(EventKind::Reachend)),
        ] {
            assert_eq!(
                s.report_window(id, at).unwrap().edge,
                edge,
                "marked={marked} at={at}"
            );
            drain(&mut s);
        }
    }
}
