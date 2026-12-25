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
        (300., 3_100., 13, "start", true),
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
    let (mut s, id) = list_of(height, 1_000.);
    let key = Value::Number(40.);
    let revealed = s.reveal_row("feed", &key, "start", None, Some(900.), false);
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
    s.prepare_reveal(element, block, smooth).unwrap();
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
    s.prepare_reveal(target, "start", false).unwrap();
    let list = s.list(id).unwrap();
    assert_eq!(list.index.borrow().prefix(5), Some(2. * 140. + 3. * 100.));
}
