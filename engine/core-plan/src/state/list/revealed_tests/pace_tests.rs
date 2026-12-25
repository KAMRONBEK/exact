//! How many tall rows one report of a scrolling UIKit list enters and releases
//! (LLP 1172.002 E8).
use super::measurement_tests::uikit_list;
use super::*;

const PORT: f64 = 800.;

/// The rows one revision of a scroll entered and released.
type Turn = (Vec<usize>, Vec<usize>);

/// Scroll as the host does: skip the reports the quiet interval covers, and check after
/// every step that rows fill the port and the refill guard around it.
fn scroll(s: &mut Session, id: SlotId, steps: &[f64]) -> Vec<Turn> {
    let mut at = s.window_position(id).unwrap().0;
    let mut turns = Vec::new();
    for step in steps {
        at = (at + step).clamp(0., s.window_position(id).unwrap().1);
        // UIKit projects a fast movement before it stays silent (`enqueueScroll`).
        let ahead = match step.abs() {
            n if n > PORT * 0.25 => 4.5 * step,
            n if n > 40. => 2. * step,
            _ => 0.,
        };
        let quiet = s
            .window_quiet_interval(id)
            .is_some_and(|(lo, hi)| [at, at + ahead].iter().all(|at| (lo..=hi).contains(at)));
        if !(quiet && s.move_quiet_window(id, at)) {
            let old = mounted_rows(s, id);
            settle(s, id, at);
            // Measuring a row above the reader moves the offset.
            at = s.window_position(id).unwrap().0;
            let new = mounted_rows(s, id);
            let only = |a: &[usize], b: &[usize]| {
                a.iter()
                    .filter(|i| !b.contains(i))
                    .copied()
                    .collect::<Vec<_>>()
            };
            let turn = (only(&new, &old), only(&old, &new));
            if turn != (vec![], vec![]) {
                turns.push(turn);
            }
        }
        let mut rows = mounted_rows(s, id);
        let list = s.list(id).unwrap();
        // The other rows must do, because a change of the rows takes the waiting one away.
        rows.retain(|row| Some(*row) != list.passed);
        let index = list.index.borrow();
        // A jump lands on a smaller buffer (LLP 1250.001 D4).
        let guard = match list.jump_buffer {
            None => PORT * crate::lists::QUIET_MARGIN,
            Some(_) => 0.,
        };
        assert!(
            index.prefix(rows[0]).unwrap() <= (at - guard).max(0.)
                && index.prefix(rows[rows.len() - 1] + 1).unwrap()
                    >= (at + PORT + guard).min(index.total_height()),
            "rows {rows:?} leave a gap at {at}"
        );
    }
    turns
}

fn list(rows: usize, height: &str, estimate: f64) -> (Session, SlotId) {
    let (mut s, id) = uikit_list(
        &format!(
            r#"component App:
  view:
    list virtualized=true listStyle="none" height=800 width=120 estimated-item-height={estimate} testId="window":
      for i in range({rows}) key=i:
        view height={height}
"#
        ),
        PORT as i32,
    );
    settle(&mut s, id, 0.);
    (s, id)
}

fn legs(speed: f64, steps: usize) -> Vec<f64> {
    let down = vec![speed; steps];
    let up = vec![-speed; steps / 2];
    [down.clone(), up.clone(), down, up].concat()
}

#[test]
fn a_report_enters_one_tall_row_and_releases_one_with_it() {
    // The second list learns each height only when the row mounts.
    for estimate in [740., 300.] {
        for speed in [2., 33., 60.] {
            let (mut s, id) = list(60, "740", estimate);
            let turns = scroll(&mut s, id, &legs(speed, (24_000. / speed) as usize));
            assert!(turns.len() > 40, "{speed}: {} refills", turns.len());
            for (new, old) in &turns {
                assert!(
                    new.len() <= 1 && old.len() <= 1,
                    "{speed}: {new:?} for {old:?}"
                );
            }
            let lone = turns.iter().filter(|t| t.0.len() != t.1.len()).count();
            assert!(lone <= 3, "{speed}: {lone} rows without a pair");
        }
    }
}

#[test]
fn a_slow_scroll_over_tall_rows_never_takes_the_lead_of_a_fling() {
    for height in ["740", "(300 + i * 97 % 611)", "1768"] {
        let (mut s, id) = list(40, height, 560.);
        for step in legs(33., 400) {
            scroll(&mut s, id, &[step]);
            assert_eq!(s.list(id).unwrap().lead_mult, [1., 1.], "{height}");
        }
        // More than half a viewport a frame still reaches further (LLP 1250.001).
        settle(&mut s, id, 4000.);
        for _ in 0..4 {
            scroll(&mut s, id, &[500.]);
            let [_, ahead] = s.list(id).unwrap().lead_mult;
            assert!(ahead >= 1.35, "{height}: {ahead}");
        }
    }
}

#[test]
fn a_passed_tall_row_waits_for_a_row_to_enter() {
    let (mut s, id) = list(60, "(300 + i * 97 % 611)", 560.);
    for speed in [3., 33., 60.] {
        let turns = scroll(&mut s, id, &legs(speed, (12_000. / speed) as usize));
        let alone = turns.iter().filter(|t| t.0.is_empty()).count();
        assert!(
            alone * 5 <= turns.len(),
            "{speed}: {alone} of {} refills only released rows",
            turns.len()
        );
    }
}

#[test]
fn a_waiting_row_lends_no_quiet_distance_on_the_way_back() {
    let (mut s, id) = list(60, "740", 740.);
    for start in [0., 3_000., 9_000.] {
        settle(&mut s, id, start);
        let waits = (0..200).any(|_| {
            scroll(&mut s, id, &[20.]);
            s.list(id).unwrap().passed.is_some()
        });
        assert!(waits, "no row waited after {start}");
        scroll(&mut s, id, &[-20.; 60]);
    }
}

#[test]
fn only_a_row_behind_the_reader_waits() {
    // A report mounts rows by their estimates, and measuring them releases the ones ahead
    // again. The reader never passed those.
    for down in [true, false] {
        let (mut s, id) = list(60, "400", 200.);
        if !down {
            settle(&mut s, id, 9000.);
            settle(&mut s, id, 9000.);
        }
        for step in [200., 250.].repeat(12) {
            scroll(&mut s, id, &[if down { step } else { -step }]);
            let at = s.window_position(id).unwrap().0;
            let list = s.list(id).unwrap();
            let index = list.index.borrow();
            let behind = |row| {
                if down {
                    index.prefix(row + 1).unwrap() <= at
                } else {
                    index.prefix(row).unwrap() >= at + PORT
                }
            };
            assert!(list.passed.is_none_or(behind), "{:?} at {at}", list.passed);
        }
    }
}

#[test]
fn shorter_rows_leave_with_their_window() {
    for height in [20., 64., 280.] {
        let (mut s, id) = list(400, &height.to_string(), height);
        for step in legs(33., 60) {
            scroll(&mut s, id, &[step]);
            assert_eq!(s.list(id).unwrap().passed, None, "{height}");
        }
    }
}

#[test]
fn rows_fill_the_port_while_heights_prove_other_than_estimated() {
    for (rows, height, estimate) in [
        (400, "64", 50.),
        (120, "260", 200.),
        (90, "(80 + i * 97 % 611)", 380.),
        (90, "(80 + i * 97 % 611)", 900.),
        (90, "(i % 3 == 1 ? 0 : 740)", 740.),
        (30, "1768", 1500.),
    ] {
        for speed in [3., 33., 90., 400., 760., 900.] {
            let (mut s, id) = list(rows, height, estimate);
            // `scroll` checks the port and the guard after every step.
            let turns = scroll(&mut s, id, &legs(speed, (12_000. / speed) as usize));
            assert!(!turns.is_empty(), "{height} at {speed}");
        }
    }
}

#[test]
fn a_waiting_row_leaves_when_the_rows_change() {
    let source = r#"component App
  state rows = 60
  action cut()
    rows = 6
  view
    list virtualized=true listStyle="none" height=800 width=120 estimated-item-height=740 testId="window"
      for i in range(rows) key=i
        view height=740
"#;
    let (mut s, id) = uikit_list(source, PORT as i32);
    settle(&mut s, id, 0.);
    let waits = (0..400).any(|_| {
        scroll(&mut s, id, &[33.]);
        s.list(id).unwrap().passed.is_some_and(|row| row >= 6)
    });
    assert!(waits, "no row waited");
    s.action(exact_plan::ActionsId(0), &[]).unwrap();
    drain(&mut s);
    assert_eq!(s.list(id).unwrap().passed, None);
    assert!(mounted_rows(&s, id).iter().all(|row| *row < 6));
}
