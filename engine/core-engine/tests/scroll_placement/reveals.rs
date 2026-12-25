//! Which rows stand when a reveal moves the clips (LLP 1172.002.001).
use super::*;
use exact_core_engine::{HostCommand, RevealPosition};

/// A 200-point list of 40-point rows whose `jump` runs `command`. Row 2 grows with the count.
fn jump(command: &str, options: &str) -> Lab {
    let app = source(options, 200).replace(r#"scrollIntoView("feed", 0, block="start")"#, command);
    let app = app.replace("row testId=", "row id=`row-${i}` testId=");
    let app = app.replace(
        "i == 180 && count > 200 ? 60",
        "i == 2 && count > 200 ? 400",
    );
    Lab::from_source(&app, Some(0.))
}

/// The last row that stands while the list rests at its start.
fn last(lab: &mut Lab) -> usize {
    let stands = |row: &usize| lab.mounted(&format!("item-{row}"));
    (0..200).take_while(stands).count() - 1
}

#[test]
fn an_instant_reveal_mounts_the_rows_it_will_show() {
    let last = last(&mut jump("focus()", ""));
    let padding = "scroll-padding-bottom=160";
    let mut gaps = Vec::new();
    for (row, target, options) in [
        (last, r#""feed", ROW, block="start""#, ""),
        // An explicit offset counts from the row's top.
        (last, r#""feed", ROW, block="end", offset=0"#, ""),
        // AppKit jumps a viewport or more at once.
        (last, r#""feed", ROW, behavior="smooth""#, ""),
        // The mounted rows would fill the port without the padding.
        (last - 3, r#""feed", ROW, block="end""#, padding),
        (last, r#""row-ROW", block="start""#, ""),
    ] {
        let target = target.replace("ROW", &row.to_string());
        let mut lab = jump(&format!("scrollIntoView({target})"), options);
        lab.press("jump");
        if !lab.mounted(&format!("item-{}", row + 4)) {
            gaps.push(target);
        }
    }
    assert!(gaps.is_empty(), "{gaps:#?}");
}

#[test]
fn a_row_that_grows_in_the_turn_of_a_reveal_moves_the_rows_it_will_show() {
    let last = last(&mut jump("focus()", ""));
    let grow = "count = count + 1\n    scrollIntoView";
    let mut lab = jump(&format!(r#"{grow}("row-{last}", block="start")"#), "");
    lab.press("jump");
    for row in last..last + 5 {
        assert!(lab.mounted(&format!("item-{row}")), "row {row}");
    }
}

#[test]
fn a_reveal_out_of_view_carries_the_end_that_it_cancels() {
    let command = "count = count + 1\n    scrollIntoView(\"row-ROW\", block=\"start\")";
    let app = source("scrollFollowEnd=true", 20)
        .replace("row testId=", "row id=`row-${i}` testId=")
        .replace(r#"scrollIntoView("feed", 0, block="start")"#, command);
    let at_end = |app: &str| {
        let mut lab = Lab::from_source(app, Some(0.5));
        lab.drag_to(600., 600.);
        lab.notice(1, 600.);
        lab
    };
    let mut lab = at_end(&app);
    let first = (0..20).find(|row| lab.mounted(&format!("item-{row}")));
    let mut lab = at_end(&app.replace("ROW", &first.unwrap().to_string()));
    lab.press("jump");
    let end = lab.row().expect("the measured end");
    assert_eq!((end.kind, end.input_epoch), (0, 1));
}

#[test]
fn an_offset_far_outside_its_row_counts_from_the_row_there() {
    for (offset, first) in [(3_000, 100), (-800, 5)] {
        let mut lab = jump(
            &format!(r#"scrollIntoView("feed", 25, block="start", offset={offset})"#),
            "",
        );
        lab.press("jump");
        for row in first..first + 5 {
            assert!(lab.mounted(&format!("item-{row}")), "{offset}: row {row}");
        }
        let h = lab.snapshot.header;
        let shown = Acknowledgement::new(h.session, h.revision, h.generation);
        let commands = lab.engine.take_frame_reveals(shown);
        let [HostCommand::Reveal(node, RevealPosition::Offset(bits))] = commands[..] else {
            panic!("{commands:?}");
        };
        let top = lab.snapshot.item(node).unwrap().node.y;
        assert_eq!(top + f32::from_bits(bits), 1_000. + offset as f32);
    }
}
