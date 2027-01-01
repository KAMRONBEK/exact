//! The core's own counted work for each Rows operation and each Notes turn on its
//! product links, in a development build, at 10 and 10,000 rows: the scene, layout and
//! demand counters `CoreEngine::work` exports, beside the instruction table.
use exact_core_cost::drive::{notes_reply, notes_turn, rows_op, NotesStep, Op};
use exact_core_cost::*;

fn counted(n: usize, op: Op) -> Vec<(String, i64)> {
    let decoded = decode(product::rows::BYTES);
    let mut readings = vec![];
    let e = product::rows::core(&decoded);
    rows_op(e, n, op, |e| readings.push(counts(e)));
    let before = if readings[0].is_empty() {
        readings[1].iter().map(|(k, _)| (k.clone(), 0)).collect()
    } else {
        readings[0].clone()
    };
    delta(&before, &readings[1])
}

/// The counters exist in a development build alone.
fn development() {
    assert!(cfg!(debug_assertions), "counting is development-only");
}

#[test]
#[ignore = "development counters over every Rows operation at 10 and 10,000 rows"]
fn rows_counted_work() {
    development();
    let sizes: Vec<usize> = std::env::var("EXACT_CORE_COST_SIZES")
        .map(|v| v.split(',').map(|n| n.parse().unwrap()).collect())
        .unwrap_or(vec![10, 10_000]);
    for &n in &sizes {
        for op in Op::matrix(n) {
            let work = counted(n, op);
            println!(
                "COUNTED {}",
                serde_json::json!({"n": n, "op": op.name(n), "work": work})
            );
        }
    }
}

/// Notes' press to the detail, typed character, Back and one-row reply, on the plan its
/// product links, with `n` notes listed.
fn counted_notes(n: usize, step: Option<NotesStep>) -> Vec<(String, i64)> {
    let decoded = decode(product::notes::BYTES);
    let mut readings = vec![];
    let e = product::notes::core(&decoded);
    let sample = match step {
        Some(step) => notes_turn(e, n, step, |e| readings.push(counts(e))),
        None => notes_reply(e, n, |e| readings.push(counts(e))),
    };
    let work = delta(&readings[0], &readings[1]);
    if step.is_none() {
        // The row fills the scroll port. A longer title leaves its button in place.
        assert_eq!(sample.changed, 1, "only the title changes at {n} rows");
        for (name, value) in &work {
            if name == "layout.host_measurements" {
                assert!(*value <= 1, "measured the title {value} times at {n} rows");
            }
        }
    }
    work
}

/// The flat law on the real plan (LLP 1190 C4): a Notes turn asks the driver for the same
/// layout work, and reads as many scene rows, whatever the list holds.
fn notes_work_is_flat(long: usize) {
    development();
    for (op, step) in [
        ("notes-press", Some(NotesStep::Press)),
        ("notes-type", Some(NotesStep::Type)),
        ("notes-back", Some(NotesStep::Back)),
        ("notes-reply-one", None),
    ] {
        let work = |n| {
            let work = counted_notes(n, step);
            println!(
                "COUNTED {}",
                serde_json::json!({"n": n, "op": op, "work": work})
            );
            let held = |(name, _): &(String, i64)| {
                name.starts_with("layout.") || name == "scene.reader_row_reads"
            };
            work.into_iter().filter(held).collect::<Vec<_>>()
        };
        assert_eq!(work(10), work(long), "{op}: the work grew");
    }
}

#[cfg(debug_assertions)]
#[test]
fn notes_turns_do_no_more_work_for_a_longer_list() {
    notes_work_is_flat(100);
}

#[test]
#[ignore = "development counters over Notes' turns at 10 and 10,000 notes"]
fn notes_counted_work() {
    notes_work_is_flat(10_000);
}
