//! A turn of `turn_async` that the host drops at a checkpoint leaves the session as it was
//! before the turn or as the turn makes it, and the outcome says which.
use exact_core::{
    keyed::KeyedEdit, layout_seam::*, style_ir::*, CoreFault, CoreSession, CoreVerdict, SlotId,
    Turn,
};
use std::{
    future::Future,
    pin::pin,
    task::{Context, Waker},
};

#[path = "keyed/support.rs"]
mod common;

fn high(px: i32) -> StyleSite {
    let rule = StyleRule {
        selector: Selector::default(),
        specificity: 1,
        order: 0,
        property: StylePropId::HEIGHT,
        operand: StyleOperand::Value(StyleValue::Length(px * 64)),
    };
    StyleSite::new(StyleIr::compile(&[rule]).unwrap())
}

/// What the host can read of the boxes: the published height of each, and the style that the
/// next turn would compare an edit with.
fn heights(s: &CoreSession, boxes: &[SlotId]) -> Vec<(i32, StyleValue)> {
    let reader = s.reader();
    let published = |id| reader.get(id).unwrap().layout.unwrap().rect.height;
    let height = |&id| (published(id), s.computed_style(id).unwrap().height);
    boxes.iter().map(height).collect()
}

/// Makes a turn that gives each of 150 boxes another height, drops it after each number of
/// polls, and looks at the session. Returns how many drops left a committed turn.
fn drop_at_each_poll(refuse: bool) -> usize {
    let mut s = CoreSession::new(7);
    s.set_layout_factory(Some(exact_core_layout::driver_all_without_inline));
    let sites = [10, 20].map(high);
    let kind = LayoutKind::Container;
    let boxes = s.turn(|t| {
        let space = Constraints::new(100 * 64, 100 * 64);
        let root = t.layout_node("", None, kind, space, StyleSite::default())?;
        let row = |_| {
            t.layout_node(
                "",
                Some(root),
                kind,
                Constraints::default(),
                sites[0].clone(),
            )
        };
        (0..150).map(row).collect::<Result<Vec<_>, _>>()
    });
    let boxes = boxes.unwrap();
    let all = |at: usize| vec![([640, 1280][at], StyleValue::Length([640, 1280][at])); 150];
    let (mut now, mut committed) = (0, 0);
    for polls in 1.. {
        let next = 1 - now;
        let site = &sites[next];
        let edit = async |t: &mut Turn<'_>| {
            for &id in &boxes {
                t.set_layout_style(id, site.clone())?;
            }
            t.propose_effect(polls as u64)?;
            t.view_layout_async(boxes[0]).await?;
            if refuse {
                return Err(CoreFault::InvalidPlan);
            }
            Ok(())
        };
        let (epoch, outcomes) = (s.reader().epoch(), s.outcomes().len());
        let ended = {
            let mut turn = pin!(s.turn_async(edit));
            let mut cx = Context::from_waker(Waker::noop());
            (0..polls).any(|_| turn.as_mut().poll(&mut cx).is_ready())
        };
        let outcome = s.outcomes().get(outcomes);
        let done = outcome.is_some_and(|turn| turn.refusal.is_none());
        if done {
            now = next;
            committed += 1;
        }
        assert!(!(done && refuse) && (done || refuse || !ended));
        assert_eq!(
            heights(&s, &boxes),
            all(now),
            "after {polls} polls, committed {done}"
        );
        assert_eq!(
            s.reader().epoch(),
            epoch + u64::from(done),
            "after {polls} polls"
        );
        let effects = if done { vec![polls as u64] } else { vec![] };
        assert_eq!(s.drain_effects(), effects, "after {polls} polls");
        if ended {
            break;
        }
    }
    // The session still takes a turn.
    let last = s.turn(|t| {
        let site = &sites[1 - now];
        boxes
            .iter()
            .try_for_each(|&id| t.set_layout_style(id, site.clone()))
    });
    assert_eq!(last, Ok::<_, CoreVerdict>(()));
    assert_eq!(heights(&s, &boxes), all(1 - now));
    committed
}

#[test]
fn a_refused_turn_dropped_at_any_checkpoint_leaves_nothing() {
    assert_eq!(drop_at_each_poll(true), 0);
}

#[test]
fn a_committed_turn_dropped_at_any_checkpoint_stays_whole() {
    assert!(
        drop_at_each_poll(false) > 1,
        "no checkpoint after the commit"
    );
}

/// A session with a list of 40 rows, a text, and a box around 20 texts.
fn page() -> (CoreSession, [SlotId; 3]) {
    let (mut s, list) = common::mount(false);
    common::apply(
        &mut s,
        list,
        (0..40).map(|i| common::insert(i, i)).collect(),
    );
    let [text, boxed] = s
        .turn(|t| {
            let (none, plain) = (Constraints::default(), StyleSite::default);
            let space = Constraints::new(100 * 64, 100 * 64);
            let root = t.layout_node("", None, LayoutKind::Container, space, plain())?;
            let text = t.layout_node("before", Some(root), LayoutKind::Text, none, plain())?;
            let boxed = t.layout_node("", Some(root), LayoutKind::Container, none, plain())?;
            for _ in 0..20 {
                t.layout_node("a", Some(boxed), LayoutKind::Text, none, plain())?;
            }
            Ok([text, boxed])
        })
        .unwrap();
    common::settle(&mut s);
    (s, [list, text, boxed])
}

/// Every box a reader has, the rows of the list in their order, and the timers.
fn seen(s: &mut CoreSession, list: SlotId) -> (Vec<String>, Vec<SlotId>, u32) {
    let (reader, rows) = (s.reader(), s.collection(list).unwrap());
    let order = rows.order();
    let ids = (0..order.len()).map(|i| order.select_logical(i).unwrap());
    let ids: Vec<_> = ids.collect();
    let shown = (0..200).filter_map(|slot| reader.get(SlotId::initial(slot)));
    let shown = shown.map(|node| format!("{:?} {:?}", node.text, node.layout));
    let shown = shown.chain(
        ids.iter()
            .map(|&id| reader.get(id).unwrap().text.try_string().unwrap()),
    );
    (shown.collect(), ids, s.door().live_timers())
}

/// One turn removes a box with children, deletes, inserts and moves rows, sets a text and
/// starts a timer. Dropped anywhere, it leaves the page as it was or as `turn` makes it.
#[test]
fn a_turn_of_many_kinds_dropped_at_any_checkpoint_leaves_all_or_nothing() {
    let edits = |t: &mut Turn<'_>, [list, text, boxed]: [SlotId; 3]| {
        t.remove(boxed)?;
        let rows = t.collection(list).unwrap();
        let row = |i| rows.order().select_logical(i).unwrap();
        let mut edits: Vec<_> = (0..16).map(|i| KeyedEdit::Delete(row(2 * i))).collect();
        edits.push(KeyedEdit::Move {
            id: row(39),
            dest_after_removal: 0,
        });
        edits.extend((0..16).map(|i| common::insert(i, 200 + i)));
        let base = rows.base();
        t.apply_keyed(exact_core::keyed::KeyedReceipt { base, edits })?;
        t.set_text(text, "after")?;
        t.schedule_timer()?;
        t.propose_effect(5)
    };
    let (mut whole, at) = page();
    let old = seen(&mut whole, at[0]);
    whole.turn(|t| edits(t, at)).unwrap();
    let new = seen(&mut whole, at[0]);
    assert_ne!(old, new);
    let timers = whole.take_scheduled_timers().len();
    let revision = |s: &mut CoreSession| {
        let revision = s.take_revision()?;
        let splices = revision.delta.child_splices().count();
        Some((revision.epoch, revision.delta.records().count(), splices))
    };
    let published = revision(&mut whole);
    for refuse in [true, false] {
        let mut kept = 0;
        for polls in 1.. {
            let (mut s, at) = page();
            let outcomes = s.outcomes().len();
            let ended = {
                let mut turn = pin!(s.turn_async(async |t| {
                    edits(t, at)?;
                    t.view_layout_async(at[1]).await?;
                    (!refuse).then_some(()).ok_or(CoreFault::InvalidPlan)
                }));
                let mut cx = Context::from_waker(Waker::noop());
                (0..polls).any(|_| turn.as_mut().poll(&mut cx).is_ready())
            };
            let done = (s.outcomes().get(outcomes)).is_some_and(|turn| turn.refusal.is_none());
            let words = format!("after {polls} polls, refused {refuse}, committed {done}");
            assert!(!(done && refuse) && (done || refuse || !ended), "{words}");
            kept += usize::from(done);
            assert_eq!(
                &seen(&mut s, at[0]),
                if done { &new } else { &old },
                "{words}"
            );
            assert_eq!(
                s.take_scheduled_timers().len(),
                if done { timers } else { 0 }
            );
            assert_eq!(s.drain_effects().len(), usize::from(done), "{words}");
            let expected = published.filter(|_| done);
            assert_eq!(revision(&mut s), expected, "{words}");
            if !done {
                // Nothing of the turn is left in the way of the same edits.
                s.turn(|t| edits(t, at)).unwrap();
                assert_eq!(seen(&mut s, at[0]).0, new.0, "{words}");
            }
            if ended {
                break;
            }
        }
        assert_eq!(kept > 1, !refuse, "{kept} drops after the commit");
    }
}
