use super::*;
use crate::Data;

use crate::components;

#[derive(Clone, Copy, Debug, PartialEq, Data)]
struct A(u32);
#[derive(Clone, Copy, Debug, PartialEq, Data)]
struct B(u32);
#[derive(Clone, Debug, PartialEq)]
struct Token(std::rc::Rc<u32>, u32);
components! { looks: [A, B, Token], }

#[test]
fn overlay_retains_reordered_keys_and_retires_only_absent_rows() {
    let mut view = View::default();
    for range in [0..512, 128..640, 128..640, 0..0] {
        let mut tick = view.tick();
        for i in range.clone() {
            let id = if range.start == 0 { i } else { 767 - i };
            tick.instance(&id).look(A(id));
        }
        let run = tick.run;
        view.apply(run, false, false);
        let mut actual: Vec<_> = view.looks().instances::<A>().map(|(_, a)| a.0).collect();
        actual.sort_unstable();
        assert_eq!(actual, range.collect::<Vec<_>>());
    }
}

#[test]
fn overlay_logs_new_rows_then_removals_in_previous_declaration_order() {
    use crate::Change::{Added, Removed};

    let mut view = View::default();
    let entity = |index| Entity {
        index,
        generation: 0,
    };
    let mut apply = |ids: &[u32]| {
        let since = view.looks().serial();
        let mut tick = view.tick();
        for &id in ids {
            tick.look(entity(id), A(0));
        }
        let run = tick.run;
        view.apply(run, false, false);
        view.looks()
            .changes(since)
            .map(|row| (row.change(), row.owner().clone()))
            .collect::<Vec<_>>()
    };
    apply(&[2, 8, 1, 5]);
    assert_eq!(
        apply(&[2, 5, 7, 4, 7]),
        [
            (Added, Owner::Entity(entity(7))),
            (Added, Owner::Entity(entity(4))),
            (Removed, Owner::Entity(entity(8))),
            (Removed, Owner::Entity(entity(1))),
        ]
    );
}

#[cfg(debug_assertions)]
#[test]
fn overlay_publication_visits_only_its_current_bands() {
    fn highlight(view: &mut View, band: Option<u32>) -> u64 {
        let before = view.looks.committed_band_visits();
        let mut tick = view.tick();
        if let Some(band) = band {
            tick.look(
                Entity {
                    index: band * 256,
                    generation: 0,
                },
                A(1),
            );
        }
        let run = tick.run;
        view.apply(run, false, false);
        view.looks.committed_band_visits() - before
    }
    for bands in [8, 64] {
        for delayed in [true, false] {
            let mut view = View::default();
            view.looks.delay_overlay_settle = delayed;
            for band in 0..bands {
                highlight(&mut view, Some(band));
            }
            highlight(&mut view, None);
            let empty = highlight(&mut view, None);
            let one = highlight(&mut view, Some(0));
            eprintln!("{bands} bands, delayed={delayed}: empty={empty}, one={one}");
            assert_eq!((empty, one) == (0, 1), !delayed);
        }
    }
}

fn declare(view: &mut View, reversed: bool) -> ViewReport {
    let mut tick = view.tick();
    if reversed {
        tick.ordered_instance("post").look(B(2));
        tick.ordered_instance("post").look(A(1));
    } else {
        tick.ordered_instance("post").look(A(1));
        tick.ordered_instance("post").look(A(2));
    }
    let run = tick.run;
    view.apply(run, false, false)
}

#[test]
fn ordered_declarations_keep_repeated_types_and_publish_reordering() {
    let mut view = View::default();
    assert_eq!(declare(&mut view, false).added, 2);
    assert_eq!(view.looks.instances::<A>().count(), 2);
    let report = declare(&mut view, true);
    assert_eq!((report.added, report.removed), (1, 1));
    assert_eq!(view.looks.instances::<A>().count(), 1);
    assert_eq!(view.looks.instances::<B>().count(), 1);
}

#[test]
fn overlay_checks_slot_birth_after_recycling_and_releases_staged_values() {
    use std::rc::Rc;

    let mut view = View::default();
    let token = Rc::new(1);
    let mut apply = |keys: &[u32], stale: bool| {
        let mut tick = view.tick();
        for key in keys {
            tick.instance(key).look(Token(token.clone(), *key));
        }
        if stale {
            // Send the first declaration to the second key's newer slot.
            tick.run.rows[0].2.slot = tick.run.rows[1].2.slot;
        }
        let run = tick.run;
        let report = view.apply(run, false, false);
        assert_eq!(Rc::strong_count(&token), keys.len() + 1);
        report
    };
    assert_eq!(apply(&[1, 2], false).added, 2);
    assert_eq!(apply(&[1], false).removed, 1);
    assert_eq!(apply(&[1, 3], false).added, 1);
    assert_eq!(apply(&[1, 3], true).kept, 2);
    assert_eq!(apply(&[1], false).removed, 1);
    assert_eq!(apply(&[], false).removed, 1);
}
