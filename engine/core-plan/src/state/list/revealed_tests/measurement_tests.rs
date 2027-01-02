use super::*;
use crate::lists::index::work::entries;
use crate::state::work_tests::allocation_work;

#[cfg(not(any(exact_host_appkit, exact_core_no_std)))]
#[test]
fn quiet_steps_keep_the_reader_and_refill_from_the_last_report() {
    let source = r#"component App:
  view:
    list virtualized=true listStyle="none" height=200 width=120 estimated-item-height=40 testId="window":
      for i in range(80) key=i:
        view height=40
"#;
    for direction in [1., -1.] {
        let start = 1400.;
        let mut quiet = boot(source);
        let mut every = boot(source);
        let id = quiet.target("window").unwrap();
        let other = every.target("window").unwrap();
        for (s, list) in [(&mut quiet, id), (&mut every, other)] {
            settle(s, list, start - direction * 200.);
            settle(s, list, start);
        }
        // A 200-point report leaves 190 points of measured travel in front.
        for i in 1..=16 {
            let at = start + direction * f64::from(i) * 12.5;
            settle(&mut every, other, at);
            assert_eq!(quiet.move_quiet_window(id, at), i < 16);
            if i == 16 {
                settle(&mut quiet, id, at);
                assert_eq!(
                    quiet.window_quiet_interval(id),
                    crate::lists::fixed_row_interval(start, at, 200., 3200., 40.)
                );
            }
            assert_eq!(quiet.window_position(id), every.window_position(other));
            assert_eq!(
                quiet.observed_window_position(id),
                every.observed_window_position(other)
            );
            let visible = |s: &Session, list| {
                mounted_rows(s, list)
                    .into_iter()
                    .filter(|&i| {
                        let top = i as f64 * 40.;
                        top < at + 200. && top + 40. > at
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(visible(&quiet, id), visible(&every, other));
        }
    }
}

#[cfg(not(any(exact_host_appkit, exact_core_no_std)))]
#[test]
fn resizing_after_quiet_travel_matches_reporting_every_step() {
    let source = r#"component App:
  view:
    list virtualized=true listStyle="none" height="100%" width=120 estimated-item-height=40 testId="window":
      for i in range(80) key=i:
        view height=40
"#;
    let plan = contract::compile(source).unwrap();
    for height in [200, 320, 40] {
        let resize = |quiet| {
            let mut s = crate::boot(&plan, 1, Constraints::new(120 * 64, 250 * 64)).unwrap();
            drain(&mut s);
            let id = s.target("window").unwrap();
            settle(&mut s, id, 1200.);
            settle(&mut s, id, 1400.);
            // The final resize makes the 150 points of travel exceed three viewports.
            for at in [1450., 1500., 1550.] {
                if quiet {
                    assert!(s.move_quiet_window(id, at));
                } else {
                    settle(&mut s, id, at);
                }
            }
            s.resize_roots(&[id], Constraints::new(120 * 64, height * 64))
                .unwrap();
            let (at, target) = s.window_preparation(id).unwrap();
            assert_eq!(at, 1550.);
            let frame = s.measure_window(id, at, target).unwrap();
            assert_eq!(s.list(id).unwrap().quiet_origin, None);
            if !frame.measured {
                assert!(s.measure_window(id, at, target).unwrap().measured);
            }
            (mounted_rows(&s, id), s.window_quiet_interval(id))
        };
        assert_eq!(resize(true), resize(false), "height {height}");
    }
}

#[cfg(exact_host_appkit)]
#[test]
fn mac_nearest_reveal_keeps_the_clip_covered_when_selection_reverses() {
    let mut s = boot(
        r#"component App:
  state selected = 0
  action select(i: number):
    selected = i
  view:
    list id="threads" testId="threads" listStyle="none" virtualized=true estimated-item-height=20 height=196 width=120:
      for i in range(80) key=i:
        view height=20 background-color=(i == selected ? "blue" : "white")
"#,
    );
    let id = s.target("threads").unwrap();
    settle(&mut s, id, 0.);
    // Repainting each selection invalidates row measurements. AppKit can
    // move down inside the quiet interval without reporting its position.
    for row in (1..=30).chain((22..30).rev()) {
        let key = Value::Number(f64::from(row));
        s.action(ActionsId(0), core::slice::from_ref(&key)).unwrap();
        s.reveal_row("threads", &key, ["nearest"; 2], None, None, false)
            .unwrap()
            .unwrap();
        drain(&mut s);
    }
    // Row 30 leaves the clip at 424..620. Moving back to row 22 keeps
    // that clip in place, including the bottom of row 21.
    let mounted = mounted_rows(&s, id);
    assert!((21..=30).all(|i| mounted.contains(&i)), "{mounted:?}");
}

#[cfg(exact_host_appkit)]
#[test]
fn mac_nearest_reveal_preserves_the_reader_across_inbox_edits() {
    let mut s = boot(
        r#"component App:
  state selected = 0
  state inset = 120
  state delivered = 0
  derive rows = range(80).map(i => i - delivered)
  action select(i: number, top: number, count: number):
    selected = i
    inset = top
    delivered = count
  view:
    list id="threads" testId="threads" listStyle="none" virtualized=true estimated-item-height=20 height=196 width=120 box-sizing="border-box" padding-top=inset:
      for i in rows key=i:
        view height=20 background-color=(i == selected ? "blue" : "white")
"#,
    );
    let id = s.target("threads").unwrap();
    let select = |s: &mut Session, key, padding, delivered| {
        let args = [key, padding, delivered].map(Value::Number);
        s.action(ActionsId(0), &args).unwrap();
        s.reveal_row("threads", &args[0], ["nearest"; 2], None, None, false)
            .unwrap()
            .unwrap();
        s.publish_list(id, PLACEMENT_PIXEL, false);
        drain(s);
        let mounted = mounted_rows(s, id);
        assert!((17..=27).all(|i| mounted.contains(&i)), "{mounted:?}");
    };
    settle(&mut s, id, 544.);
    s.publish_list(id, PLACEMENT_PIXEL, false);
    // AppKit can move to 470 without a report. Its clip spans 350..546
    // in row coordinates, including part of rows 17 and 27.
    let (lo, hi) = s.window_quiet_interval(id).unwrap();
    assert!((lo..=hi).contains(&470.));
    select(&mut s, 22., 120., 0.);
    let at = s.report_list(id, 470., 1524., false, PLACEMENT_PIXEL);
    settle(&mut s, id, at);
    // Reducing the padding preserves the reading row. An explicit reveal
    // then cancels the anchor movement from ten new rows above it.
    select(&mut s, 20., 40., 0.);
    assert_eq!(s.window_position(id).unwrap().0, 390.);
    select(&mut s, 16., 40., 10.);
    assert_eq!(s.list_request(id), None);
    assert_eq!(s.window_position(id).unwrap().0, 390.);
}

#[test]
fn a_keyed_reveal_counts_prepended_heights_once() {
    let source = r#"component App:
  state start = 10
  state height = 60
  action prepend(count: number):
    start = start - count
  action grow:
    height = 70
  view:
    list id="chat" testId="chat" listStyle="none" virtualized=true estimated-item-height=40 height=160 width=120:
      for i in range(20).slice(start, 20) key=i:
        view height=(i == 9 ? height : 40)
"#;
    // Two new rows leave the target mounted. Ten require a new window.
    for (count, top) in [(2., 100.), (10., 420.)] {
        let mut s = boot(source);
        let id = s.target("chat").unwrap();
        settle(&mut s, id, 0.);
        s.publish_list(id, PLACEMENT_PIXEL, false);
        s.action(ActionsId(0), &[Value::Number(count)]).unwrap();
        s.publish_list(id, PLACEMENT_PIXEL, false);
        let (row, _) = s
            .reveal_row("chat", &Value::Number(10.), ["start"; 2], None, None, false)
            .unwrap()
            .unwrap();
        s.publish_list(id, PLACEMENT_PIXEL, false);
        assert_eq!(f64::from(s.core().reader_frame(row).unwrap()[1]), top);
        let maximum = top + 10. * 40. - 160.;
        let at = s.report_list(id, top, maximum, false, PLACEMENT_PIXEL);
        settle(&mut s, id, at);
        s.publish_list(id, PLACEMENT_PIXEL, false);
        assert_eq!(s.list_request(id), None, "prepended {count} rows");
        assert_eq!(s.window_position(id), Some((top, maximum)));

        // A later change above the reader still needs an anchor correction.
        s.action(ActionsId(1), &[]).unwrap();
        settle(&mut s, id, top);
        s.publish_list(id, PLACEMENT_PIXEL, false);
        assert_eq!(s.window_position(id), Some((top + 10., maximum + 10.)));
        if PLACES {
            assert_eq!(
                s.list_request(id).unwrap().payload,
                crate::PlacementPayload::Delta { run: 1, total: 10. }
            );
        }
    }
}

#[test]
fn matching_measurements_leave_mounted_keys_alone() {
    let measure = |len| {
        let source = r#"component App
  view
    list listStyle="none" virtualized=true initial-item-count=3 estimated-item-height=5 height=96 width=120 testId="window"
      for i in range(200) key=`prefix-${i}`
        view height=5 testId=`row-${i}`
"#.replace("prefix", &"x".repeat(len));
        let mut s = boot(&source);
        let id = s.target("window").unwrap();
        settle(&mut s, id, 0.);
        let first = s.report_window(id, 102.).unwrap();
        assert!(!first.measured);
        drain(&mut s);
        let row = s.target("row-45").unwrap();
        let ready = |s: &Session| s.list(id).unwrap().index.borrow().is_measured_at(45);
        assert!(!ready(&s));
        s.limits().outcome_records = s.core().outcomes().len();
        assert!(s.report_window(id, 102.).is_err());
        assert!(!ready(&s), "refusal must roll back measured heights");
        s.limits().outcome_records = usize::MAX;
        let (calls, bytes) = allocation_work(|| {
            let next = s.report_window(id, 102.).unwrap();
            assert!(next.measured);
            assert_eq!((next.offset, next.maximum), (102., 904.));
        });
        assert!(ready(&s));
        assert_eq!(s.target("row-45"), Some(row));
        assert!(s.take_revision().is_none());
        let (lo, hi) = s.window_quiet_interval(id).unwrap();
        assert!(lo <= 102. && hi > 102.);
        let before = entries();
        let (_, moved) = allocation_work(|| {
            let next = s.report_window(id, 102.25).unwrap();
            assert!(next.measured);
            assert_eq!(next.offset, 102.25);
        });
        let visited = entries() - before;
        eprintln!("prefix={len} confirmation={bytes} step={moved} calls={calls} entries={visited}");
        assert!(visited <= 512, "scanned the index again: {visited} entries");
        assert_eq!(s.window_position(id), Some((102.25, 904.)));
        assert_eq!(s.target("row-45"), Some(row));
        assert!(s.take_revision().is_none());
        assert!(
            bytes <= 8 * 1024,
            "rebuilt the measured window in {bytes} bytes"
        );
        assert!(
            moved <= 8 * 1024,
            "rebuilt the window on a small step: {moved}"
        );
        bytes
    };
    let short = measure(8);
    let long = measure(1024);
    assert!(long <= short + 512, "copied row keys: {short} to {long}");
}

#[test]
fn a_short_list_retries_only_the_refused_edge() {
    use EventKind::{Reachend, Reachstart};
    let mut s = boot(
        r#"component App
  state seen = false
  action reached
    seen = true
  view
    list listStyle="none" virtualized=true estimated-item-height=20 height=96 width=120 reachstart=reached reachend=reached testId="window"
      for i in range(3) key=i
        view height=20
"#,
    );
    let id = s.target("window").unwrap();
    for edge in [Reachstart, Reachend] {
        assert_eq!(s.report_window(id, 0.).unwrap().edge, Some(edge));
        s.rearm_window(id, edge);
        assert_eq!(s.report_window(id, 0.).unwrap().edge, Some(edge));
    }
    assert_eq!(s.report_window(id, 0.).unwrap().edge, None);
}

#[test]
fn a_small_step_can_cross_a_reach_margin_without_changing_rows() {
    let mut s = boot(
        r#"component App
  state seen = false
  action reached
    seen = true
  view
    list listStyle="none" virtualized=true estimated-item-height=20 height=96 width=120 reach-margin="2px" reachstart=reached testId="window"
      for i in range(100) key=i
        view height=20
"#,
    );
    let id = s.target("window").unwrap();
    settle(&mut s, id, 22.25);
    let held = mounted_rows(&s, id);
    let prepare = crate::lists::WindowTarget::Prepare(None);
    assert_eq!(
        s.report_window(id, 21.75).unwrap().edge,
        Some(EventKind::Reachstart)
    );
    assert_eq!(s.report_window(id, 21.75).unwrap().edge, None);
    assert_eq!(s.measure_window(id, 21.75, prepare).unwrap().edge, None);
    assert_eq!(s.report_window(id, 21.75).unwrap().edge, None);
    assert_eq!(s.measure_window(id, 22.25, prepare).unwrap().edge, None);
    assert_eq!(s.measure_window(id, 21.75, prepare).unwrap().edge, None);
    assert_eq!(
        s.report_window(id, 21.75).unwrap().edge,
        Some(EventKind::Reachstart)
    );
    assert_eq!(mounted_rows(&s, id), held);
    assert!(s.take_revision().is_none());
}

#[test]
fn changed_row_heights_still_refill_a_nested_window_at_rest() {
    let mut s = boot(
        r#"component App
  state short = false
  action shrink
    short = true
  view
    column
      for group in [1] key=group
        list listStyle="none" virtualized=true estimated-item-height=8 height=96 width=120 testId="window"
          for i in range(200) key=i
            view height=(short ? 4 : 8) testId=`row-${i}`
"#,
    );
    let id = s.target("window").unwrap();
    settle(&mut s, id, 0.);
    let first = s.target("row-0").unwrap();
    assert!(s.target("row-26").is_none());
    s.action(exact_plan::ActionsId(0), &[]).unwrap();
    drain(&mut s);
    assert!(s.window_quiet_interval(id).is_none());
    settle(&mut s, id, 0.);
    assert_eq!(s.target("row-0"), Some(first));
    let count = if cfg!(exact_host_appkit) { 51 } else { 48 };
    assert_eq!(mounted_rows(&s, id), (0..count).collect::<Vec<_>>());
    assert!(s.target(&format!("row-{}", count - 1)).is_some());
    assert!(s.target(&format!("row-{count}")).is_none());
    assert!(s.window_quiet_interval(id).is_some());
    let extent = 200. * 8. - count as f64 * 4. - 96.;
    assert_eq!(s.window_position(id), Some((0., extent)));
}

#[test]
fn a_matching_window_retires_the_last_measured_read_of_a_cell() {
    let mut s = boot(
        r#"component App
  state label = "old"
  action change
    label = "new"
  view
    column
      button press=change aria-label="Change" testId="change" height=24
      for group in [1] key=group
        list listStyle="none" virtualized=true estimated-item-height=24 height=96 width=120 testId="window"
          for i in range(32) key=i
            Row(i=i, label=label)

component Row
  props
    i: number
    label: string
  state shown = true
  action hide
    shown = false
  view
    button press=hide testId=`hide-${i}` height=24 aria-label="Hide"
      text (shown && i == 0 ? label : "fixed") testId=`text-${i}`
"#,
    );
    let id = s.target("window").unwrap();
    settle(&mut s, id, 2.);
    let rows = mounted_rows(&s, id);
    let text = s.target("text-0").unwrap();
    assert_eq!(s.reader().get(text).unwrap().text, "old");
    s.dispatch(s.target("hide-0").unwrap(), EventKind::Press, None)
        .unwrap();
    drain(&mut s);
    settle(&mut s, id, 2.25);
    assert_eq!(mounted_rows(&s, id), rows);
    assert_eq!(s.reader().get(text).unwrap().text, "fixed");
    let before = s.core().table_work().read().ports_visited;
    s.dispatch(s.target("change").unwrap(), EventKind::Press, None)
        .unwrap();
    assert_eq!(s.core().table_work().read().ports_visited, before);
    assert_eq!(s.reader().get(text).unwrap().text, "fixed");
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
pub(super) fn uikit_list(source: &str, height: i32) -> (Session, SlotId) {
    let plan = contract::compile(source).unwrap();
    let s = crate::boot_selected(
        &plan,
        1,
        Constraints::new(120 * 64, height * 64),
        "/",
        0.,
        crate::DYNAMIC.in_column(crate::StyleColumn::Ios),
    )
    .unwrap();
    let id = s.target("window").unwrap();
    (s, id)
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
#[test]
fn a_jump_to_the_end_measures_the_tall_row_above_the_landing() {
    let (mut s, id) = uikit_list(
        r#"component App:
  view:
    list virtualized=true listStyle="none" height=100 width=120 estimated-item-height=80 testId="window":
      for i in range(40) key=i:
        view height=(i == 37 ? 40 : i > 37 ? 75 : 80)
"#,
        100,
    );
    drain(&mut s);
    settle(&mut s, id, 0.);
    settle(&mut s, id, 3100.);
    let (top, end) = s.window_position(id).unwrap();
    assert_eq!((top, end), (3050., 3050.));
    settle(&mut s, id, top - 60.);
    assert_eq!(s.window_position(id), Some((2990., 3050.)));
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
#[test]
fn uikit_prepares_rows_exposed_by_a_shorter_header_without_scrolling() {
    for count in [1, 30] {
        let (mut s, id) = uikit_list(
            &format!(
                r#"component App:
  state count = {count}
  state header = 1500
  state selected = false
  action select:
    selected = !selected
  action load:
    header = 40
    count = 30
  view:
    list virtualized=true listStyle="none" height=640 width=120 estimated-item-height=120 testId="window":
      for i in range(count) key=i:
        view height=(i == 0 ? header : 120) background-color=(selected ? "blue" : "white")
"#
            ),
            640,
        );
        settle(&mut s, id, 0.);
        assert!(!mounted_rows(&s, id).contains(&5));
        s.action(ActionsId(1), &[]).unwrap();
        if count == 30 {
            // A repaint in the same revision must preserve the height change.
            s.action(ActionsId(0), &[]).unwrap();
        }
        if let Some((at, target)) = s.window_preparation(id) {
            s.measure_window(id, at, target).unwrap();
        }
        // The header and five rows now fill the 640-point viewport.
        let rows = mounted_rows(&s, id);
        assert!(
            rows.starts_with(&[0, 1, 2, 3, 4, 5]),
            "initial count {count}, mounted after load {rows:?}"
        );
        assert!(!rows.contains(&29));
        assert!(s.window_preparation(id).is_none());
        drain(&mut s);
        s.action(ActionsId(0), &[]).unwrap();
        assert!(s.window_remeasures(id));
        assert!(
            s.window_preparation(id).is_none(),
            "only the colour changed"
        );
    }
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
#[test]
fn uikit_skips_measurement_when_a_zero_height_row_keeps_its_height() {
    let (mut s, id) = uikit_list(
        r#"component App:
  state selected = false
  state label = "old"
  action repaint:
    selected = !selected
  action rename:
    label = "new"
  view:
    list virtualized=true listStyle="none" height=640 width=120 estimated-item-height=88 testId="window":
      for i in range(50) key=i:
        view height=(i == 2 ? 0 : 88) background-color=(selected ? "blue" : "white"):
          text label
"#,
        640,
    );
    settle(&mut s, id, 0.);
    assert_eq!(s.list(id).unwrap().index.borrow().height(2), Some(0.));
    for action in [0, 0, 0, 0, 0, 1] {
        s.action(ActionsId(action), &[]).unwrap();
        assert!(s.core().has_revision());
        assert!(s.window_preparation(id).is_none());
        drain(&mut s);
    }
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
#[test]
fn uikit_skips_measurement_when_repainting_appended_rows_with_estimates() {
    let (mut s, id) = uikit_list(
        r#"component App:
  state count = 4
  state selected = false
  action append:
    count = 50
  action repaint:
    selected = true
  view:
    list virtualized=true listStyle="none" height=640 width=120 estimated-item-height=120 testId="window":
      for i in range(count) key=i:
        view height=88 background-color=(selected ? "blue" : "white")
"#,
        640,
    );
    settle(&mut s, id, 0.);
    s.action(ActionsId(0), &[]).unwrap();
    assert!(s.window_preparation(id).is_none());
    drain(&mut s);
    assert!(mounted_rows(&s, id).contains(&4));
    assert_eq!(s.list(id).unwrap().index.borrow().height(4), Some(120.));
    s.action(ActionsId(1), &[]).unwrap();
    assert!(s.window_remeasures(id));
    assert!(s.window_preparation(id).is_none());
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
#[test]
fn a_loaded_picture_is_measured_before_publication_only_above_the_reader() {
    let source = r#"component App:
  view:
    list virtualized=true listStyle="none" height=200 width=120 estimated-item-height=40 testId="window":
      for i in range(80) key=i:
        column min-height=40 align-items="flex-start":
          image `https://door.example/${i}.png` testId=`picture-${i}`
"#;
    let plan = contract::compile(source).unwrap();
    let mut links = crate::DYNAMIC.in_column(crate::StyleColumn::Ios);
    links.property_mask |= crate::IMAGES;
    // Rows 10 to 14 are visible at 400 points.
    for (at, row, height, measures) in [
        (400., 8, 100., true),
        (400., 9, 100., true),
        (400., 8, 30., false),
        (400., 10, 100., false),
        (400., 12, 100., false),
        (400., 16, 100., false),
        (0., 0, 100., false),
        (0., 2, 100., false),
    ] {
        let mut s = crate::boot_selected(
            &plan,
            1,
            Constraints::new(120 * 64, 200 * 64),
            "/",
            0.,
            links,
        )
        .unwrap();
        let id = s.target("window").unwrap();
        settle(&mut s, id, at);
        let picture = s.target(&format!("picture-{row}")).unwrap();
        s.set_intrinsic_sizes([(picture, Some((60., height)))].into_iter())
            .unwrap();
        assert_eq!(
            s.window_preparation(id).is_some(),
            measures,
            "a picture of {height} points in row {row} at {at}"
        );
    }
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
#[test]
fn uikit_keeps_mounted_cards_for_the_return_from_either_edge() {
    let source = r#"component App:
  state page = 0
  action replace:
    page = page + 1
  view:
    list virtualized=true listStyle="none" height=96 width=120 estimated-item-height=72 testId="window":
      for i in range(12) key=`${page}-${i}`:
        column height=72:
          for j in range(14) key=j:
            text `Item ${i}.${j}` height=5
"#;
    for option in [
        "reachstart=replace",
        "reachend=replace",
        "scrollFollowEnd=true",
    ] {
        // A taller card would wait for the next one to enter.
        let source = source.replace("height=72", "height=30");
        let (mut s, id) = uikit_list(
            &source.replace("listStyle", &format!("{option} listStyle")),
            96,
        );
        for at in [0., 36., 0.] {
            settle(&mut s, id, at);
        }
        assert_eq!(mounted_rows(&s, id), [0, 1, 2, 3, 4, 5, 6], "{option}");
    }
    for (edge, direction, first) in [(0., 1., 0), (768., -1., 8)] {
        let (mut s, id) = uikit_list(source, 96);
        settle(&mut s, id, edge);
        assert_eq!(mounted_rows(&s, id).len(), 3, "no extra cards on opening");
        let quiet = s.window_quiet_interval(id).unwrap();
        let back = edge + direction * 30.;
        settle(&mut s, id, back);
        assert_eq!(mounted_rows(&s, id), (first..first + 4).collect::<Vec<_>>());
        let slots = |s: &Session| {
            s.list(id)
                .unwrap()
                .mounted
                .iter()
                .map(|m| m.slot)
                .collect::<Vec<_>>()
        };
        let before = slots(&s);
        for at in [edge, edge, back, edge] {
            settle(&mut s, id, at);
            assert_eq!(slots(&s), before);
            if at == edge {
                assert_eq!(s.window_quiet_interval(id), Some(quiet));
            }
            assert_eq!(s.window_position(id), Some((at, 768.)));
        }
        assert!(s.move_quiet_window(id, back));
        assert_eq!(s.window_quiet_interval(id), Some(quiet));
        assert!(s.move_quiet_window(id, edge));
        s.action(exact_plan::ActionsId(0), &[]).unwrap();
        drain(&mut s);
        assert_eq!(
            mounted_rows(&s, id).len(),
            3,
            "no spare cards after replacement"
        );
    }
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
#[test]
fn uikit_crossing_a_tall_card_keeps_the_previous_card_for_the_next_report() {
    let source = r#"component App:
  view:
    list virtualized=true listStyle="none" height=800 width=120 estimated-item-height=1768 testId="window":
      for i in range(12) key=i:
        view height=1768 testId=`card-${i}`
"#;
    let (mut s, id) = uikit_list(source, 800);
    for at in [0., 240., 2080.] {
        settle(&mut s, id, at);
    }
    assert_eq!(mounted_rows(&s, id), [0, 1, 2, 3]);
    let card = s.target("card-2").unwrap();
    // The rest of the last card is no quiet distance.
    assert_eq!(s.window_quiet_interval(id).unwrap().1, 2360.);
    settle(&mut s, id, 5600.);
    assert_eq!(mounted_rows(&s, id), [2, 3]);
    assert!(s.window_quiet_interval(id).is_none());
    settle(&mut s, id, 5680.);
    assert_eq!(mounted_rows(&s, id), [2, 3, 4]);
    assert_eq!(s.target("card-2"), Some(card));
    settle(&mut s, id, 16000.);
    assert_eq!(mounted_rows(&s, id), [8, 9]);
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
#[test]
fn uikit_quiet_steps_gradually_reduce_the_fling_buffer() {
    let source = r#"component App:
  view:
    list virtualized=true listStyle="none" height=800 width=120 estimated-item-height=65 testId="window":
      for i in range(82) key=i:
        view height=65
"#;
    for (start, direction, step, buffer) in [
        (0., 1., 800., 1200.),
        (4530., -1., 800., 1200.),
        (0., 1., 1440., 1944.),
        (4530., -1., 1440., 1944.),
        (0., 1., 1600., 2160.),
        (4530., -1., 1600., 2160.),
    ] {
        let (mut s, id) = uikit_list(source, 800);
        settle(&mut s, id, start);
        settle(&mut s, id, start + direction * step);
        // Count rows from the starting edge so the same bounds apply both ways.
        let front = |s: &Session| {
            let rows = mounted_rows(s, id);
            if direction > 0. {
                rows.last().unwrap() + 1
            } else {
                82 - rows[0]
            }
        };
        let mut edge = front(&s);
        let mut travel = step;
        let lead = |edge: usize, travel| (edge * 65) as f64 - travel - 800.;
        assert!((buffer..buffer + 65.).contains(&lead(edge, travel)));

        // UIKit skips small steps inside the quiet interval.
        let mut reports = 0;
        let interval = |s: &Session| {
            let (lo, hi) = s.window_quiet_interval(id).unwrap();
            s.window_coast_interval(id)
                .map_or((lo, hi), |(a, b)| (lo.max(a), hi.min(b)))
        };
        let mut quiet = interval(&s);
        for _ in 0..64 {
            travel += 32.;
            let at = start + direction * travel;
            if !(quiet.0..=quiet.1).contains(&at) {
                settle(&mut s, id, at);
                reports += 1;
                quiet = interval(&s);
                let next = front(&s);
                assert!(
                    (edge..=edge + 6).contains(&next),
                    "at {at}, edge {edge} to {next}"
                );
                edge = next;
            }
            assert!(lead(edge, travel) >= 520., "lost the refill guard at {at}");
        }
        assert!(lead(edge, travel) < 865., "still carrying the fling buffer");
        assert!(reports <= 7, "{reports} reports for 64 steps");
    }
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
#[test]
fn uikit_only_shortens_quiet_travel_for_small_rows_without_a_scroll_handler() {
    let source = r#"component App
  state position = 0
  action moved(x: number, y: number)
    position = y
  view
    list virtualized=true listStyle="none" height=800 width=120 estimated-item-height=280 testId="window"
      for i in range(82) key=i
        view height=280
"#;
    // At 280 points a row just fits the ordinary quiet distance.
    for (height, limit) in [("280", Some(1220.)), ("281", None)] {
        let (mut s, id) = uikit_list(&source.replace("280", height), 800);
        settle(&mut s, id, 0.);
        settle(&mut s, id, 800.);
        assert_eq!(s.window_coast_interval(id).map(|q| q.1), limit, "{height}");
    }
    let source = source
        .replace("280", "65")
        .replace("listStyle", "scroll=moved listStyle");
    let (mut s, id) = uikit_list(&source, 800);
    settle(&mut s, id, 0.);
    settle(&mut s, id, 1600.);
    assert_eq!(s.window_quiet_interval(id), None);
    assert_eq!(mounted_rows(&s, id).last(), Some(&70));
    settle(&mut s, id, 1632.);
    assert_eq!(mounted_rows(&s, id).last(), Some(&49));
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
#[test]
fn uikit_does_not_refill_a_retained_end_early() {
    let source = r#"component App
  view
    list virtualized=true listStyle="none" height=800 width=120 estimated-item-height=65 testId="window"
      for i in range(36) key=i
        view height=65
"#;
    for (start, at, expected) in [
        (0., 400., (f64::NEG_INFINITY, 825.)),
        (1540., 1140., (715., f64::INFINITY)),
    ] {
        let (mut s, id) = uikit_list(source, 800);
        for offset in [0., 800., start, at] {
            settle(&mut s, id, offset);
        }
        assert_eq!(mounted_rows(&s, id).len(), 36);
        assert_eq!(s.window_coast_interval(id), None);
        assert_eq!(s.window_quiet_interval(id), Some(expected));
    }
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
#[test]
fn a_row_that_returns_before_publication_uses_its_new_height() {
    let (mut s, id) = uikit_list(
        r#"component App:
  state away = false
  state header = 1500
  action move:
    away = !away
    header = 40
  view:
    list virtualized=true listStyle="none" height=640 width=120 estimated-item-height=40 testId="window":
      for i in range(100) key=(away ? 99 - i : i):
        view height=((away ? 99 - i : i) == 0 ? header : 40) testId=`item-${away ? 99 - i : i}`
"#,
        640,
    );
    settle(&mut s, id, 0.);
    let height = |s: &Session| s.list(id).unwrap().index.borrow().total_height();
    assert_eq!(height(&s), 5460.);
    s.action(ActionsId(0), &[]).unwrap();
    assert!(s.target("item-0").is_none());
    s.action(ActionsId(0), &[]).unwrap();
    assert!(s.target("item-0").is_some());
    if let Some((at, target)) = s.window_preparation(id) {
        s.measure_window(id, at, target).unwrap();
    }
    assert_eq!(height(&s), 4000.);
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
#[test]
fn a_returning_row_measured_at_the_estimate_uses_its_new_height() {
    // Each item is its key plus its height, so only the changed row is invalidated.
    let (mut s, id) = uikit_list(
        r#"component App:
  state away = false
  state first = 40
  derive rows = range(100).map(i => away ? 99 - i : i).map(i => i * 1000 + (i == 0 ? first : 40))
  action move:
    away = !away
    first = 100
  view:
    list virtualized=true listStyle="none" height=640 width=120 estimated-item-height=40 testId="window":
      for row in rows key=(row - row % 1000):
        view height=(row % 1000) testId=`item-${row - row % 1000}`
"#,
        640,
    );
    settle(&mut s, id, 0.);
    let height = |s: &Session| s.list(id).unwrap().index.borrow().total_height();
    assert_eq!(height(&s), 4000.);
    s.action(ActionsId(0), &[]).unwrap();
    assert!(s.target("item-0").is_none());
    s.action(ActionsId(0), &[]).unwrap();
    assert!(s.target("item-0").is_some());
    if let Some((at, target)) = s.window_preparation(id) {
        s.measure_window(id, at, target).unwrap();
    }
    assert_eq!(height(&s), 4060.);
}

#[test]
fn a_page_at_the_start_goes_in_front_of_the_reader_and_behind_a_leading_row() {
    let source = r#"component App
  state first = 100
  state leads = true
  state asked = 0
  action page
    first = first - 20
  action last
    first = first - 20
    leads = false
  action drop
    first = first + 1
  action ask
    asked = asked + 1
  view
    list listStyle="none" virtualized=true estimated-item-height=20 height=100 width=120 testId="list"
      for i in range(50) key=(leads && i == 0 ? "status" : `${first + i - (leads ? 1 : 0)}`)
        view height=TALL
"#;
    // Rows taller than their estimate are measured in a second pass.
    for (option, height) in [("", 20.), ("reachstart=ask", 20.), ("reachstart=ask", 45.)] {
        let source = source.replace("listStyle", &format!("{option} listStyle"));
        let source = source.replace("TALL", &height.to_string());
        // The leading row stays, goes with the last page, or stays while the row after it goes.
        for (action, row) in [Some(21), Some(20), None].into_iter().enumerate() {
            let mut s = boot(&source);
            let id = s.target("list").unwrap();
            settle(&mut s, id, 0.);
            let (_, end) = s.window_position(id).unwrap();
            s.report_list(id, 0., end, false, crate::PLACEMENT_PIXEL);
            s.publish_list(id, crate::PLACEMENT_PIXEL, false);
            s.action(exact_plan::ActionsId(action as u32), &[]).unwrap();
            while let Some((at, target)) = s.list_preparation(id) {
                s.measure_window(id, at, target).unwrap();
            }
            drain(&mut s);
            let row = row.filter(|_| !option.is_empty());
            // The reader's first row after the leading one stays where it was.
            let index = s.list(id).unwrap().index.borrow();
            let expected = row.map_or(0., |row| index.prefix(row).unwrap() - height);
            let (offset, _) = s.window_position(id).unwrap();
            assert_eq!(offset, expected, "{option} {height} action {action}");
        }
    }
}

const HALF_ROWS: &str = r#"component App:
  view:
    list virtualized=true listStyle="none" height="100%" width=120 estimated-item-height=40 testId="window":
      for i in range(80) key=i:
        view height="50%" testId=`item-${i}`
"#;

#[test]
fn resizing_percentage_rows_invalidates_offscreen_measurements() {
    let mut s = boot(HALF_ROWS);
    let id = s.target("window").unwrap();
    let first_measured = |s: &Session| s.list(id).unwrap().index.borrow().range_measured(0..1);
    settle(&mut s, id, 0.);
    settle(&mut s, id, 1600.);
    assert!(!mounted_rows(&s, id).contains(&0));
    assert!(first_measured(&s));
    s.resize_roots(&[id], Constraints::new(120 * 64, 300 * 64))
        .unwrap();
    settle(&mut s, id, 1600.);
    assert!(!first_measured(&s));
    settle(&mut s, id, 0.);
    assert_eq!(s.list(id).unwrap().index.borrow().height(0), Some(150.));
}

#[cfg(not(exact_core_no_std))]
#[test]
fn a_half_point_resize_ends_quiet_travel_for_percentage_rows() {
    let mut s = boot(HALF_ROWS);
    let id = s.target("window").unwrap();
    settle(&mut s, id, 0.);
    assert!(s.move_quiet_window(id, 1.));
    s.resize_roots(&[id], Constraints::new(120 * 64, 250 * 64 + 32))
        .unwrap();
    assert!(!s.move_quiet_window(id, 2.));
    settle(&mut s, id, 2.);
    assert_eq!(s.list(id).unwrap().index.borrow().height(0), Some(125.25));
    assert!(s.move_quiet_window(id, 3.));
}

#[test]
fn percentage_rows_measure_the_margin_box_after_clamping() {
    for (style, top, height, extent) in [
        ("margin-bottom=8", 0, 150, 632.),
        ("padding=12", 0, 174, 696.),
        (r#"border-width=4 border-style="solid""#, 0, 158, 632.),
        ("padding=12 max-height=80", 0, 104, 416.),
        (
            r#"padding=12 box-sizing="border-box" max-height=80"#,
            0,
            80,
            320.,
        ),
        (
            r#"padding=12 box-sizing="border-box" max-height=12"#,
            0,
            24,
            96.,
        ),
        ("max-height=80", 0, 80, 320.),
        ("min-height=160 margin-top=4", 4, 160, 656.),
    ] {
        let source = HALF_ROWS
            .replace("range(80)", "range(4)")
            .replace("view height", &format!("view {style} height"));
        let mut s = boot(&source);
        let id = s.target("window").unwrap();
        s.resize_roots(&[id], Constraints::new(120 * 64, 300 * 64))
            .unwrap();
        settle(&mut s, id, 0.);
        let reader = s.reader();
        let row = reader
            .get(s.target("item-0").unwrap())
            .unwrap()
            .layout
            .unwrap()
            .rect;
        assert_eq!(
            (row.y, row.height, row.width),
            (top * 64, height * 64, 120 * 64),
            "{style}"
        );
        assert_eq!(s.window_extent(id), Some(extent), "{style}");
    }
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
#[test]
fn percentage_rows_use_the_current_content_height_after_padding_changes() {
    let source = HALF_ROWS
        .replace(
            "  view:",
            "  state inset = 0\n  action pad:\n    inset = 50\n  view:",
        )
        .replace(
            "list virtualized",
            r#"list box-sizing="border-box" padding-bottom=inset virtualized"#,
        );
    let (mut s, id) = uikit_list(&source, 250);
    settle(&mut s, id, 0.);
    settle(&mut s, id, 1600.);
    assert!(!mounted_rows(&s, id).contains(&0));
    assert_eq!(s.list(id).unwrap().index.borrow().height(0), Some(125.));
    s.action(ActionsId(0), &[]).unwrap();
    drain(&mut s);
    settle(&mut s, id, 1600.);
    assert!(!s.list(id).unwrap().index.borrow().range_measured(0..1));
    settle(&mut s, id, 0.);
    assert_eq!(s.list(id).unwrap().index.borrow().height(0), Some(100.));
}

#[test]
fn hidden_percentage_rows_leave_no_gap() {
    let source = HALF_ROWS
        .replace("range(80)", "range(4)")
        .replace("view height", r#"view display="none" height"#);
    let mut s = boot(&source);
    let id = s.target("window").unwrap();
    settle(&mut s, id, 0.);
    assert_eq!(s.window_extent(id), Some(0.));
}

#[cfg(all(target_os = "linux", not(any(exact_host_appkit, exact_core_no_std))))]
#[test]
fn a_long_step_away_from_either_edge_covers_the_next_step() {
    let mut s = boot(
        r#"component App
  view
    list listStyle="none" virtualized=true estimated-item-height=5 height=100 width=120 testId="window"
      for i in range(500) key=i
        view height=5
"#,
    );
    let id = s.target("window").unwrap();
    for (start, direction) in [(0., 1.), (2400., -1.)] {
        settle(&mut s, id, start);
        let at = start + direction * 270.;
        settle(&mut s, id, at);
        let rows = mounted_rows(&s, id);
        let next = at + direction * 270.;
        let first = (next / 5.) as usize;
        assert!((first..first + 20).all(|i| rows.contains(&i)), "{rows:?}");
        assert_eq!(rows.len(), 94);
        assert_eq!(
            s.window_quiet_interval(id),
            crate::lists::fixed_row_interval(start, at, 100., 2500., 5.)
        );
        assert!(s.move_quiet_window(id, at + direction * 204.));
        settle(&mut s, id, next);
        assert_eq!(mounted_rows(&s, id).len(), 104);
    }
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
mod replacement {
    use super::*;
    use crate::lists::WindowTarget;

    fn scrolled(places: bool) -> (Session, SlotId) {
        let source = r#"component App
  state rows = range(128)
  action replace(next: number[])
    rows = next
  view
    list id="window" virtualized=true listStyle="none" height=200 width=120 estimated-item-height=40 testId="window"
      for i in rows key=i
        view height=(i == 128 ? 5120 : i < -1 ? 41 : i >= 300 ? 150 : i >= 200 ? 500 : 40) testId=`row-${i}`
          view height=(i == 129 ? 5000 : 20)
"#;
        let (mut s, id) = uikit_list(source, 200);
        settle(&mut s, id, 0.);
        if places {
            s.publish_list(id, 0.5, false);
            s.report_list(id, 2600., 4920., false, 0.5);
        }
        settle(&mut s, id, 2600.);
        if places {
            s.publish_list(id, 0.5, false);
        }
        (s, id)
    }

    fn replace(s: &mut Session, id: SlotId, rows: impl IntoIterator<Item = i32>, places: bool) {
        let items = Value::list(rows.into_iter().map(|i| Value::Number(i.into())).collect());
        s.action(ActionsId(0), &[items]).unwrap();
        let mut preparation = s.window_preparation(id);
        if places {
            preparation = s.list_preparation(id).or(preparation);
        }
        let Some((mut at, target)) = preparation else {
            return;
        };
        for _ in 0..22 {
            let frame = s.measure_window(id, at, target).unwrap();
            let (corrected, maximum) = s.window_position(id).unwrap();
            at = match target {
                WindowTarget::Prepare(Some(top)) => top.clamp(0., maximum),
                WindowTarget::PrepareEnd => maximum,
                _ => corrected.clamp(0., maximum),
            };
            assert!(frame.edge.is_none());
            if frame.measured && frame.offset == at && frame.maximum == maximum {
                return;
            }
        }
        panic!("replacement did not settle");
    }

    #[test]
    fn uikit_keeps_the_viewport_when_switching_between_rows_and_a_single_card() {
        for places in [false, true] {
            let (mut s, id) = scrolled(places);
            for rows in [128..129, 0..128] {
                replace(&mut s, id, rows, places);
                assert_eq!(s.window_position(id), Some((2600., 4920.)));
                assert!(s.window_preparation(id).is_none());
                drain(&mut s);
                if places {
                    s.publish_list(id, 0.5, false);
                }
            }
            assert!((65..70).all(|i| s.target(&format!("row-{i}")).is_some()));
        }
    }

    fn reveal_start(s: &mut Session) {
        s.reveal_row(
            "window",
            &Value::Number(0.),
            ["start"; 2],
            None,
            None,
            false,
        )
        .unwrap()
        .unwrap();
    }

    #[test]
    fn a_reveal_keeps_its_destination_until_the_host_reports() {
        for publish in [false, true] {
            let (mut s, id) = scrolled(true);
            reveal_start(&mut s);
            if publish {
                s.publish_list(id, 0.5, false);
                drain(&mut s);
            }
            replace(&mut s, id, 128..129, true);
            assert_eq!(s.window_position(id).unwrap().0, 0., "published {publish}");
        }
    }

    #[test]
    fn a_replacement_can_grow_past_the_first_laid_out_end() {
        for places in [false, true] {
            let (mut s, id) = scrolled(places);
            replace(&mut s, id, 300..320, places);
            assert_eq!(s.window_position(id), Some((2600., 2800.)));
            let index = s.list(id).unwrap().index.borrow();
            assert_eq!(index.band(2600., 2800.), 17..19);
            assert!((317..320).all(|i| s.target(&format!("row-{i}")).is_some()));
            assert_eq!(s.list_shift(id), Some(0.));
            assert!(s.window_preparation(id).is_none());
        }
    }

    #[test]
    fn a_replacement_during_a_reveal_measures_back_from_its_end() {
        for (goal, align) in [(0, "start"), (127, "end")] {
            let (mut s, id) = scrolled(true);
            let key = Value::Number(goal.into());
            s.reveal_row("window", &key, [align; 2], None, None, true)
                .unwrap()
                .unwrap();
            s.publish_list(id, 0.5, false);
            s.report_list(id, 2600., 4920., true, 0.5);
            // The reveal keeps its row mounted while the rows around it are measured.
            let mut rows: Vec<i32> = (300..319).collect();
            rows.insert(if goal == 0 { 0 } else { rows.len() }, goal);
            replace(&mut s, id, rows, true);
            assert_eq!(s.window_position(id).unwrap().0, 2600., "row {goal}");
        }
    }

    #[test]
    fn a_short_replacement_settles_at_its_measured_end() {
        for places in [false, true] {
            let (mut s, id) = scrolled(places);
            replace(&mut s, id, 300..315, places);
            assert_eq!(s.window_position(id), Some((2050., 2050.)));
            assert!(s.window_preparation(id).is_none());
        }
    }

    #[test]
    fn a_long_replacement_measures_only_near_its_end() {
        for places in [false, true] {
            let (mut s, id) = scrolled(places);
            replace(&mut s, id, 0..199, places);
            drain(&mut s);
            if places {
                s.publish_list(id, 0.5, false);
                s.report_list(id, 7700., 7760., false, 0.5);
            }
            settle(&mut s, id, 7700.);
            if places {
                s.publish_list(id, 0.5, false);
            }
            // Each row is a point taller than its estimate, and no end reaches 7,700.
            replace(&mut s, id, -191..-1, places);
            let (offset, maximum) = s.window_position(id).unwrap();
            assert_eq!(offset, maximum);
            assert!(!s.list(id).unwrap().index.borrow().range_measured(0..1));
            assert!(s.window_preparation(id).is_none());
            // The next replacement gets passes of its own.
            replace(&mut s, id, 300..370, places);
            assert_eq!(s.window_position(id), Some((7700., 7990.)));
        }
    }

    #[test]
    fn measuring_back_from_the_end_does_not_ask_for_another_page() {
        let source = r#"component App
  state rows = range(128)
  state asked = false
  action replace(next: number[])
    rows = next
  action ask
    asked = true
  view
    list id="window" virtualized=true listStyle="none" height=200 width=120 estimated-item-height=40 reachend=ask testId="window"
      for i in rows key=i
        view height=(i >= 300 ? 150 : 40)
"#;
        let (mut s, id) = uikit_list(source, 200);
        for at in (0..4920).step_by(100).chain([4920]) {
            settle(&mut s, id, at.into());
        }
        // The way back to the new first row passes rows that kept their heights.
        replace(&mut s, id, (-1..0).chain(1..38).chain([300, 127]), false);
        assert_eq!(s.window_position(id), Some((1510., 1510.)));
        assert_eq!(s.report_window(id, 1510.).unwrap().edge, None);
    }

    #[test]
    fn a_pending_prepend_keeps_the_host_target_during_replacement() {
        for (places, live) in [(false, false), (true, false), (true, true)] {
            let (mut s, id) = scrolled(places);
            if live {
                s.report_list(id, 2600., 4920., true, 0.5);
            }
            replace(&mut s, id, -1..128, places);
            if places {
                s.publish_list(id, 0.5, false);
                assert!(s.list_request(id).is_some());
            }
            drain(&mut s);
            replace(&mut s, id, 128..129, places);
            assert_eq!(s.window_position(id), Some((2600., 4920.)));
            assert_eq!(s.list_shift(id), Some(40.));
            if places {
                s.publish_list(id, 0.5, false);
                assert_eq!(
                    s.list_request(id).unwrap().payload,
                    crate::PlacementPayload::Delta { run: 1, total: 40. }
                );
            }
        }
    }

    #[test]
    fn a_host_report_releases_a_reveal_without_placement() {
        let (mut s, id) = scrolled(false);
        reveal_start(&mut s);
        settle(&mut s, id, 2600.);
        replace(&mut s, id, 128..129, false);
        assert_eq!(s.window_position(id).unwrap().0, 2600.);
    }

    #[test]
    fn a_replacement_keeps_the_previous_end_pin_without_placement() {
        let source = r#"component App
  state card = false
  action replace
    card = true
  view
    list virtualized=true scrollFollowEnd=true listStyle="none" height=(card ? 180 : 200) width=120 estimated-item-height=40 testId="window"
      for i in range(card ? 1 : 128) key=(card ? 128 : i)
        view height=(card ? 6000 : 40)
"#;
        for (top, expected) in [(4920., 5820.), (2600., 2600.)] {
            let (mut s, id) = uikit_list(source, 200);
            settle(&mut s, id, 0.);
            settle(&mut s, id, top);
            s.action(ActionsId(0), &[]).unwrap();
            let (at, target) = s.window_preparation(id).unwrap();
            s.measure_window(id, at, target).unwrap();
            assert_eq!(s.window_position(id), Some((expected, 5820.)));
        }
    }

    #[test]
    fn measuring_new_rows_does_not_move_the_reader_with_their_estimates() {
        let (mut s, id) = scrolled(false);
        replace(&mut s, id, 200..220, false);
        assert_eq!(s.window_position(id).unwrap().0, 2600.);
        assert_eq!(s.list(id).unwrap().anchor_shift, 0.);
    }

    #[test]
    fn overflow_below_the_row_does_not_keep_measurement_pending() {
        let (mut s, id) = scrolled(true);
        replace(&mut s, id, 129..130, true);
        assert_eq!(s.list_port(id).unwrap().maximum, 4800.);
        assert_eq!(s.window_position(id), Some((0., 0.)));
        assert!(s.window_preparation(id).is_none());
    }
}

#[test]
fn a_jump_counts_the_heights_of_the_first_page() {
    // The first page holds rows 0 to 3, and row 3 is 80 points below the estimate.
    let source = r#"component App:
  view:
    column width="100%" direction="ltr":
      list virtualized=true listStyle="none" height=100 width="100%" initial-item-count=4 estimated-item-height=100 id="cards" testId="window":
        for i in range(40) key=i:
          view height=(i == 3 ? 20 : 100)
"#;
    for direction in ["ltr", "rtl"] {
        for first in [0., 50., 920.] {
            let mut s = boot(&source.replace("ltr", direction));
            let id = s.target("window").unwrap();
            let shown = s.report_window(id, first).unwrap();
            assert_eq!(shown.offset, first, "{direction}: the first report moved");
            drain(&mut s);
            settle(&mut s, id, first);
            settle(&mut s, id, 1920.);
            let row = s.window_row("cards", &Value::Number(20.), None).unwrap();
            assert_eq!((row.1, row.2), (1920., 100.), "{direction} from {first}");
        }
    }
}

#[test]
fn the_first_page_is_measured_at_the_width_of_the_first_report() {
    let source = r#"component App:
  view:
    list virtualized=true listStyle="none" height=100 width="100%" initial-item-count=4 estimated-item-height=100 testId="window":
      for i in range(40) key=i:
        view width="100%" aspect-ratio=2
"#;
    let mut s = boot(source);
    let id = s.target("window").unwrap();
    let height = |s: &Session, row| s.list(id).unwrap().index.borrow().height(row);
    let mut resize = |s: &mut Session, width: i32, offset| {
        s.resize_roots(&[id], Constraints::new(width * 64, 250 * 64))
            .unwrap();
        s.report_window(id, offset).unwrap();
        drain(s);
    };
    resize(&mut s, 80, 0.);
    assert_eq!(height(&s, 3), Some(40.));
    // After a later change of width, a row out of the window has no height until it returns.
    settle(&mut s, id, 0.);
    settle(&mut s, id, 1200.);
    let measured = |s: &Session| s.list(id).unwrap().index.borrow().range_measured(3..4);
    assert!(measured(&s));
    resize(&mut s, 160, 1200.);
    assert!(!measured(&s));
    settle(&mut s, id, 0.);
    assert_eq!(height(&s, 3), Some(80.));
}

#[test]
fn saving_only_window_labels_skips_the_outer_render() {
    let source = r#"component App:
  view:
    column:
      if true:
        text "Outside"
      list height=120 virtualized=true testId="list" estimated-item-height=40:
        for i in range(100) key=i:
          text (i == 2 ? "Two" : "Row") height=40 testId=`row-${i}`
"#;
    let mut s = boot(source);
    let region = s.state.as_mut().unwrap().region.as_mut().unwrap();
    assert!(region.windows().is_some() && region.rows.is_none());
    let (outer, rows) = region.windows().unwrap().charges();
    region.render = |_, _, _, _, _, _| panic!("rendered the unchanged outer region");
    let slot = s.target("row-2").unwrap();
    let saved = contract::compile(&source.replace("Two", "Second")).unwrap();
    s.save_presentation(
        crate::PlanRef::new(saved),
        crate::DYNAMIC,
        &[SlotId::initial(0)],
    )
    .unwrap();
    assert_eq!(s.reader().get(slot).unwrap().text, "Second");
    assert_eq!(s.core.repeated_row(slot).unwrap().label_bytes().unwrap(), 6);
    assert_eq!(s.windows().unwrap().charges(), (outer, rows + 3));
}
