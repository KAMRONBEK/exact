use crate::{FixedMeasure, Session};
use exact_core_plan::PlacementAck;
use exact_engine_api::{SafeAreaInsets, Viewport};
use exact_scene::{ScrollPlacement, Target};

struct Chat {
    session: Session,
}

impl Chat {
    fn open(count: usize, options: &str) -> Self {
        let source = include_str!("../tests/fixtures/list-placement/app.contract")
            .replace("state count = 200", &format!("state count = {count}"))
            .replace(r#"scroll-start="end" scrollFollowEnd=true"#, options);
        let mut chat = Self::boot(&source);
        chat.take();
        chat
    }

    fn boot(source: &str) -> Self {
        let plan = contract::compile(source).unwrap();
        assert!(exact_core_plan::lists::places(&plan));
        exact_core_link::emit(&plan).expect("the product emitter admits the same host as boot");
        let session = Session::boot(
            &plan.encode(),
            1,
            Viewport {
                width: 320.,
                height: 640.,
                font: 16.,
            },
            SafeAreaInsets::default(),
            FixedMeasure,
        )
        .unwrap();
        Self { session }
    }

    fn target(&self, name: &str) -> Target {
        let id = self
            .session
            .test_ids
            .iter()
            .find_map(|(&id, s)| (s == name).then_some(id))
            .unwrap();
        let snapshot = self.session.snapshot();
        Target::new(
            snapshot.header.revision,
            id,
            snapshot.item(id).unwrap().node.generation,
        )
    }

    fn row(&self) -> Option<ScrollPlacement> {
        self.session
            .snapshot()
            .row::<ScrollPlacement>(self.target("feed").node)
            .map(|(row, _)| *row)
    }

    fn take(&mut self) {
        let Some(bytes) = self.session.take_and_acknowledge_delta() else {
            assert!(
                self.session.last_error().is_empty(),
                "{}",
                self.session.last_error()
            );
            return;
        };
        let target = self.target("feed");
        let mut expected = b"EXLP".to_vec();
        for word in [1, target.node, target.generation] {
            expected.extend_from_slice(&word.to_le_bytes());
        }
        if let Some(row) = self.row() {
            for word in [
                row.sequence,
                row.input_epoch,
                row.kind,
                row.run,
                row.total.to_bits(),
            ] {
                expected.extend_from_slice(&word.to_le_bytes());
            }
        } else {
            expected.extend_from_slice(&0u32.to_le_bytes());
        }
        assert!(
            bytes.ends_with(&expected),
            "the wire lost a mount or request"
        );
    }

    fn press(&mut self, name: &str) {
        let button = self.target(name);
        assert!(self
            .session
            .press(button.revision, button.node, button.generation, 1));
        self.take();
    }

    fn answer(&mut self, row: Option<ScrollPlacement>, epoch: u32, offset: f64, cancelled: bool) {
        let target = self.target("feed");
        self.session.placement_answer(
            target,
            PlacementAck {
                sequence: row.map_or(0, |row| row.sequence),
                epoch,
                run: row.map_or(0, |row| row.run),
                applied: row.map_or(0., |row| f64::from(row.total)),
                offset,
                cancelled,
            },
            2,
        );
        self.take();
    }

    fn scroll(&mut self, offset: f64, maximum: f64, live: bool) {
        let target = self.target("feed");
        self.session
            .list_scroll(target, offset, maximum, live, !live, 2);
        self.take();
    }
}

#[test]
fn the_first_nonempty_window_opens_at_its_measured_end_and_tracks_only_a_pinned_reader() {
    for count in [0, 200] {
        let mut chat = Chat::open(count, r#"scroll-start="end" scrollFollowEnd=true"#);
        if count == 0 {
            assert_eq!(chat.row(), None);
            chat.press("fill");
        }
        let first = chat.row().unwrap();
        assert_eq!((first.kind, first.sequence), (0, 1));
        chat.target("item-199");
        chat.answer(Some(first), 0, 7800., false);
        assert_eq!(chat.row(), None);
        assert!(chat.session.take_delta().is_none());
        chat.press("add");
        let next = chat.row().unwrap();
        assert_eq!(next.kind, 0);
        assert!(next.sequence > first.sequence);
        chat.answer(Some(next), 0, 7840., false);
        chat.answer(None, 1, 7840., false);
        chat.scroll(7838., 7840., true);
        chat.answer(None, 1, 7838., false);
        chat.press("add");
        assert_eq!(chat.row(), None);
    }
}

#[test]
fn start_alone_never_follows_and_a_short_following_page_tracks_first_overflow() {
    let mut chat = Chat::open(20, r#"scroll-start="end""#);
    chat.answer(chat.row(), 0, 600., false);
    chat.press("add");
    assert_eq!(chat.row(), None);
    let mut chat = Chat::open(5, "scrollFollowEnd=true");
    chat.press("add");
    assert_eq!(chat.row().map(|r| r.kind), Some(0));
}

#[test]
fn a_live_reader_defers_the_end_and_cancels_the_old_epoch() {
    let mut chat = Chat::open(200, r#"scroll-start="end" scrollFollowEnd=true"#);
    let stale = chat.row().unwrap();
    chat.answer(None, 1, 0., false);
    chat.answer(Some(stale), 1, 0., true);
    chat.scroll(400., 7800., true);
    chat.press("add");
    assert_eq!(chat.row(), None);
    chat.scroll(400., 7840., false);
    chat.answer(None, 1, 400., false);
    assert_eq!(chat.row(), None);
    chat.answer(None, 2, 400., false);
    chat.scroll(7840., 7840., true);
    chat.press("add");
    assert_eq!(chat.row(), None);
    chat.scroll(7840., 7880., false);
    chat.answer(None, 2, 7840., false);
    assert_eq!(
        chat.row().map(|row| (row.kind, row.input_epoch)),
        Some((0, 2))
    );
}

#[test]
fn two_prepends_keep_the_latest_total_across_a_late_answer_and_a_stale_mount() {
    let mut chat = Chat::open(200, "");
    chat.scroll(400., 7800., false);
    chat.press("prepend");
    let first = chat.row().unwrap();
    chat.press("prepend");
    let next = chat.row().unwrap();
    assert_eq!((first.kind, first.total, next.total), (1, 40., 80.));
    assert_eq!(first.run, next.run);
    chat.answer(Some(first), 0, 440., false);
    let mut reused = chat.target("feed");
    reused.generation = reused.generation.wrapping_add(1);
    chat.session.placement_answer(
        reused,
        PlacementAck {
            sequence: next.sequence,
            epoch: 0,
            run: next.run,
            applied: 80.,
            offset: 480.,
            cancelled: false,
        },
        2,
    );
    chat.take();
    assert_eq!(chat.row(), Some(next));
    chat.answer(Some(next), 0, 480., false);
    chat.scroll(480., 7880., false);
    assert_eq!(chat.row(), None);
}

#[test]
fn a_streaming_row_changes_the_measured_end_before_the_flight_is_acknowledged() {
    // Row 180 is last. Its key and the number of rows stay constant.
    let mut chat = Chat::open(181, r#"scroll-start="end" scrollFollowEnd=true"#);
    chat.answer(chat.row(), 0, 7040., false);
    let button = chat.target("grow");
    assert!(chat
        .session
        .press(button.revision, button.node, button.generation, 1));
    assert!(chat.session.take_delta().is_some());
    let row = chat.row().unwrap();
    let target = chat.target("feed");
    assert_eq!(row.kind, 0);
    // Kotlin commits the placement, posts its echo and only then acknowledges the delta.
    chat.answer(Some(row), 0, 7060., false);
    chat.session
        .list_scroll(target, 7060., 7060., false, false, 2);
    assert!(chat.session.acknowledge_in_flight());
    chat.take();
    assert_eq!(chat.row(), None);
    assert!(chat.session.take_delta().is_none());
}

#[test]
fn a_failed_measurement_keeps_a_sibling_withdrawal_pending() {
    let mut chat = Chat::boot(
        r#"component App
  state before = 0
  state broken = 0
  action prepend
    before = 1
  action breakRows
    broken = 50
  action repair
    broken = 0
  view
    column width="100%" height="100%"
      button "Prepend" testId="prepend" press=prepend
      button "Break" testId="break" press=breakRows
      button "Repair" testId="repair" press=repair
      list virtualized=true listStyle="none" estimated-item-height=40 testId="feed" width="100%" height=200
        for i in range(before + 200) key=i - before
          row width="100%" height=40
            text i
      list virtualized=true listStyle="none" estimated-item-height=160 testId="sibling" width="100%" height=600
        for i in range(broken + 200) key=i - broken
          row width="100%" height=(i < broken ? 30 : 160)
            for j in [i] key=(i == 35 && i < broken ? j / (50 - broken) : j)
              text j
"#,
    );
    let press = |chat: &mut Chat, name| {
        let b = chat.target(name);
        assert!(chat.session.press(b.revision, b.node, b.generation, 1));
    };
    chat.session.take_and_acknowledge_delta().unwrap();
    for (list, maximum) in [("sibling", 31400.), ("feed", 7800.)] {
        chat.session
            .list_scroll(chat.target(list), 600., maximum, true, false, 2);
        chat.session.take_and_acknowledge_delta();
    }
    press(&mut chat, "prepend");
    chat.session.take_and_acknowledge_delta().unwrap();
    let row = chat.row().unwrap();
    assert_eq!(row.total, 40.);

    // The host answers in the same batch that another list refuses
    // measurement. The UI still holds the old request.
    press(&mut chat, "break");
    chat.session.placement_answer(
        chat.target("feed"),
        PlacementAck {
            sequence: row.sequence,
            epoch: 0,
            run: row.run,
            applied: 40.,
            offset: 640.,
            cancelled: false,
        },
        2,
    );
    for _ in 0..2 {
        let took = chat.session.take_delta().is_some();
        assert!(
            !took,
            "row={:?} error={}",
            chat.row(),
            chat.session.last_error()
        );
        let err = chat.session.last_error();
        assert!(err.contains("list viewport measurement refused"), "{err}");
        assert_eq!(chat.session.in_flight_seq(), 0);
        assert!(chat.session.has_pending_revision());
    }
    press(&mut chat, "repair");
    chat.session.take_and_acknowledge_delta().unwrap();
    assert_eq!(chat.row(), None);
    assert!(chat.session.take_delta().is_none());
    assert!(!chat.session.has_pending_revision());
}

#[test]
fn a_late_measurement_above_the_reader_is_paid_once() {
    let mut chat = Chat::open(200, "");
    chat.scroll(7800., 7800., true);
    chat.scroll(7300., 7800., false);
    chat.target("item-180");
    chat.press("grow");
    let row = chat.row().unwrap();
    assert_eq!((row.kind, row.total), (1, 20.));
    chat.answer(Some(row), 0, 7320., false);
    chat.scroll(7320., 7820., false);
    assert_eq!(chat.row(), None);
}

#[test]
fn a_listener_keeps_the_added_rows_mounted_when_a_drag_enters_them() {
    let source = include_str!("../tests/fixtures/list-placement/app.contract")
        .replace(r#"scroll-start="end" scrollFollowEnd=true"#, "scroll=moved")
        .replace("before = before + 1", "before = before + 40")
        .replace(
            "  action add:",
            "  state seen = \"\"\n  action moved(x: number, y: number, e: ScrollEvent)\n    seen = `${y}:${e.firstVisibleKey ?? \"-\"}`\n  action add:",
        )
        .replace(r#"button "Fill""#, "text seen testId=`seen-${seen}`\n      button \"Fill\"");
    let mut chat = Chat::boot(&source);
    chat.take();
    chat.scroll(100., 7800., true);
    chat.press("prepend");
    assert_eq!(chat.row().map(|row| row.total), Some(1600.));
    // The gesture has gone 800 points above its own start.
    chat.scroll(-800., 7800., true);
    chat.target("item-20");
    chat.target("item-24");
    chat.target("seen-0:-20");
}

#[test]
fn an_authored_top_report_mounts_the_requested_window_without_a_gesture() {
    let mut chat = Chat::open(200, "scrollTop=1600");
    let feed = chat.target("feed");
    let (position, _) = chat
        .session
        .snapshot()
        .row::<exact_scene::ScrollPosition>(feed.node)
        .unwrap();
    assert_eq!((position.axes, position.top), (2, 1600.));
    chat.session
        .list_scroll(feed, 1600., 7800., false, false, 2);
    chat.take();
    chat.target("item-40");
    assert_eq!(chat.row(), None);
    assert!(chat.session.take_delta().is_none());
}

#[test]
fn an_authored_jump_supersedes_a_prepend_and_passive_follow_once() {
    for offset in [400., 7800.] {
        let mut chat = Chat::open(
            200,
            "scrollFollowEnd=true scrollTop=(before == 0 ? 0 : 1600)",
        );
        chat.scroll(offset, 7800., true);
        chat.scroll(offset, 7800., false);
        chat.press("prepend");
        let feed = chat.target("feed");
        let (position, _) = chat
            .session
            .snapshot()
            .row::<exact_scene::ScrollPosition>(feed.node)
            .unwrap();
        assert_eq!((position.axes, position.top), (2, 1600.));
        assert_eq!(
            chat.row(),
            None,
            "passive placement overrode the jump from {offset}"
        );
        chat.session
            .list_scroll(feed, 1600., 7840., false, false, 2);
        chat.take();
        chat.target("item-40");
        chat.press("add");
        assert_eq!(chat.row(), None, "the jump left the reader pinned");
        chat.press("prepend");
        assert_eq!(chat.row().map(|r| (r.kind, r.total)), Some((1, 40.)));
    }
}

#[test]
fn the_initial_top_does_not_cancel_the_first_measured_end() {
    for count in [200, 0] {
        let mut chat = Chat::open(
            count,
            r#"scroll-start="end" scrollFollowEnd=true scrollTop=0"#,
        );
        if count == 0 {
            assert_eq!(chat.row(), None);
            chat.press("fill");
        }
        let first = chat
            .row()
            .expect("the initial top displaced the starting end");
        assert_eq!(first.kind, 0);
        chat.answer(Some(first), 0, 7800., false);
        chat.press("add");
        assert_eq!(chat.row().map(|r| r.kind), Some(0));
    }
}

#[test]
fn a_send_due_at_list_rest_starts_without_another_scroll() {
    let source = include_str!("../tests/fixtures/list-placement/app.contract").replace(
        "component App:",
        r#"type Month = { title: string }
source loadMonth() -> Month:
  url "https://example.org/month"

component App:
  mutation loaded as shape Month
  action reload:
    send loaded = loadMonth()
  task start mount:
    after(1000, reload)"#,
    );
    let source = source.replace(r#"testId="fill""#, "testId=`pending-${pending(loaded)}`");
    let mut chat = Chat::boot(&source);
    chat.take();
    chat.session.set_test_clock_ms(0.);
    chat.answer(chat.row(), 0, 7800., false);
    chat.answer(None, 1, 7800., false);
    chat.scroll(7400., 7800., false);
    let due = chat.session.next_deadline().unwrap();
    chat.session.set_test_clock_ms(due.at_ms);
    chat.answer(None, 1, 7400., false);
    chat.target("pending-true");
    assert!(chat.session.next_deadline().is_none());
    assert_eq!(chat.session.take_http_requests().len(), 1);
}

/// A strip of 96-point cards, 8 points apart, in the width of the screen. Its cards widen when
/// `grow` is pressed, and `prepend` adds one in front.
fn strip(options: &str) -> String {
    format!(
        r#"component App:
  state before = 0
  state w = 96
  action prepend:
    before = before + 1
  action grow:
    w = 150
  view:
    column width="100%" height="100%":
      button "Prepend" testId="prepend" press=prepend
      button "Grow" testId="grow" press=grow
      list id="feed" virtualized=true estimated-item-width=w display="flex" gap=8 height=(w * 1.5) testId="feed" width="100%" {options}:
        for i in range(2000 + before) key=i - before:
          view testId=`item-${{i - before}}` width=w height=40 scroll-snap-align="start":
            text i
"#
    )
}

impl Chat {
    /// The left edge of each mounted card within the list, in the order TalkBack reads them.
    fn cards(&self) -> Vec<(i32, f32)> {
        let scene = self.session.snapshot();
        let feed = scene.item(self.target("feed").node).unwrap();
        let name = |id: &u32| {
            self.session
                .test_ids
                .get(id)?
                .strip_prefix("item-")?
                .parse()
                .ok()
        };
        let card = |&slot: &u32| {
            let slot = scene.item(slot).unwrap();
            let key = slot.children.iter().find_map(name)?;
            Some((key, slot.node.x))
        };
        feed.children.iter().filter_map(card).collect()
    }
}

#[test]
fn a_strip_mounts_the_cards_near_its_port_in_reading_order() {
    let mut chat = Chat::boot(&strip(""));
    chat.take();
    let feed = chat.target("feed").node;
    assert!(chat.session.engine().reports_scroll_x(feed));
    let end = 2000. * 104. - 8. - 320.;
    for (at, first, last) in [
        (0., 0, 3),
        (1500. * 104. + 5., 1500, 1503),
        (end, 1997, 1999),
    ] {
        chat.scroll(at, end, false);
        let cards = chat.cards();
        assert!(cards.len() < 20, "{} cards at {at}", cards.len());
        for key in first..=last {
            assert!(
                cards.contains(&(key, key as f32 * 104.)),
                "{key} at {at}: {cards:?}"
            );
        }
        assert!(cards.is_sorted_by_key(|card| card.0), "{cards:?}");
        // The first movement after a jump restores the usual window around the port.
        let at = if at == end { at - 2. } else { at + 2. };
        chat.scroll(at, end, false);
        let (low, high) = chat.session.quiet_interval(feed).unwrap();
        let near = at as f32 - 1000.0..=at as f32 + 1000.0;
        assert!((low..=high).contains(&(at as f32)), "{low}..{high}");
        assert!(first == 0 || near.contains(&low), "{low}..{high}");
        assert!(last == 1999 || near.contains(&high), "{low}..{high}");
    }
}

#[test]
fn a_card_added_before_the_reader_asks_for_its_stride_along_x() {
    let mut chat = Chat::boot(&strip(""));
    chat.take();
    let end = 2000. * 104. - 8. - 320.;
    chat.scroll(1500. * 104. + 5., end, true);
    chat.press("prepend");
    let row = chat.row().unwrap();
    assert_eq!((row.kind, row.total), (1, 104.));
    chat.answer(Some(row), 0, 1501. * 104. + 5., false);
    chat.scroll(1501. * 104. + 5., end + 104., false);
    assert_eq!(chat.row(), None);
    assert!(chat.cards().contains(&(1500, 1501. * 104.)));
}

#[test]
fn cards_that_widen_with_the_screen_keep_the_first_visible_one() {
    let mut chat = Chat::boot(&strip(""));
    chat.take();
    let end = 2000. * 104. - 8. - 320.;
    chat.scroll(1500. * 104. + 5., end, false);
    chat.press("grow");
    let row = chat.row().unwrap();
    assert_eq!((row.kind, row.total), (1, 1500. * 54.));
    let at = 1500. * 158. + 5.;
    chat.answer(Some(row), 0, at, false);
    chat.scroll(at, 2000. * 158. - 8. - 320., false);
    assert_eq!(chat.row(), None);
    assert!(chat.cards().contains(&(1500, 1500. * 158.)));
}

#[test]
fn a_snapping_strip_describes_the_stops_it_has_not_built() {
    let mut chat = Chat::boot(&strip(
        r#"overflow-x="scroll" scroll-snap-type="x mandatory""#,
    ));
    chat.take();
    let feed = chat.target("feed").node;
    let snapshot = chat.session.snapshot();
    let (port, runs) = snapshot.row::<exact_scene::SnapPort>(feed).unwrap();
    assert_eq!((port.axes, runs.as_ref()), (1, "1 0 0 -8 2000 104"));
}

#[test]
fn a_strip_read_from_the_right_keeps_key_order_and_anchors_from_the_right() {
    let source = strip(r#"overflow-x="scroll" scroll-snap-type="x mandatory""#)
        .replace("column width", r#"column direction="rtl" width"#);
    let mut chat = Chat::boot(&source);
    chat.take();
    let feed = chat.target("feed").node;
    let scene = chat.session.snapshot();
    let (_, runs) = scene.row::<exact_scene::SnapPort>(feed).unwrap();
    assert_eq!(runs.as_str(), "2 0 0 -8 2000 104");
    let end = 2000. * 104. - 8. - 320.;
    for (at, key) in [(end, 0), (0., 1999), (end - 1500. * 104., 1500)] {
        chat.scroll(at, end, false);
        let cards = chat.cards();
        assert!(cards.len() < 20 && cards.is_sorted_by_key(|card| card.0));
        assert!(
            cards.contains(&(key, (1999 - key) as f32 * 104.)),
            "{cards:?}"
        );
    }
    chat.press("prepend");
    let row = chat.row().unwrap();
    assert_eq!((row.kind, row.total), (1, -104.));
    let at = end - 1500. * 104.;
    chat.answer(Some(row), 0, at, false);
    chat.scroll(at, end + 104., false);
    assert_eq!(chat.row(), None);
    assert!(chat.cards().contains(&(1500, 499. * 104.)));
}

#[test]
fn kept_fields_follow_keys_and_leave_in_request_order() {
    let mut chat = Chat::boot(
        r#"component App:
  state rows = range(200)
  state keep = [2, 3]
  action prepend:
    rows = [999].concat(rows)
  action replace:
    keep = [3, 4]
  action remove:
    rows = rows.filter(n => n != 3)
  view:
    column:
      button "Prepend" press=prepend testId="prepend"
      button "Replace" press=replace testId="replace"
      button "Remove" press=remove testId="remove"
      list virtualized=true listStyle="none" height=200 estimated-item-height=40 keep-mounted=keep testId="feed":
        for i in rows key=i:
          row height=40:
            input aria-label=`Word ${i}` testId=`word-${i}`
"#,
    );
    chat.take();
    let field = |chat: &Chat, name: &str| {
        let t = chat.target(name);
        (t.node, t.generation)
    };
    let second = field(&chat, "word-2");
    let third = field(&chat, "word-3");
    let gone = |chat: &Chat, name: &str| !chat.session.test_ids.values().any(|id| id == name);
    chat.scroll(4000., 7800., false);
    assert!(gone(&chat, "word-4"));
    chat.press("prepend");
    assert_eq!(field(&chat, "word-2"), second);
    assert_eq!(field(&chat, "word-3"), third);
    chat.press("replace");
    assert!(gone(&chat, "word-2"));
    assert_eq!(field(&chat, "word-3"), third);
    let fourth = field(&chat, "word-4");
    chat.press("remove");
    assert!(gone(&chat, "word-3"));
    assert_eq!(field(&chat, "word-4"), fourth);
}
