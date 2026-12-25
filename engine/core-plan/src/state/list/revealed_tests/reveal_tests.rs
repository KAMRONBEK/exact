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
    let revealed = s.reveal_row("feed", &key, block, None, offset, false);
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
        (300., 3_000., 15, "start", true),
    ] {
        let (mut s, id) = list(height);
        settle(&mut s, id, from);
        settle(&mut s, id, from + 20.);
        let (at, rows) = (s.window_position(id), mounted_rows(&s, id));
        let key = Value::Number(row as f64);
        let revealed = s.reveal_row("feed", &key, block, None, None, smooth);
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
        "start",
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
    let (mut s, _) = list_of(height, 1_000.);
    let key = Value::Number(40.);
    let revealed = s.reveal_row("feed", &key, "start", None, Some(900.), false);
    assert!(revealed.unwrap().is_some());
}
